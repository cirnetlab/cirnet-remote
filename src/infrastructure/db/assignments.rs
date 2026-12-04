//! Typed assignment persistence on the caller's transaction.
use serde_json::Value;
use sqlx::types::Json;

use super::write::{tx_execute, tx_query};
use super::{DbError, WriteTx};

const HEAD_COLUMNS: &str = "CAST(d.sequence AS BIGINT) AS sequence, d.assignment_id, a.owner_id,
    d.revision, d.published_revision, a.published, a.feedback_policy, d.created_at, d.updated_at";
const HEAD_JOIN: &str =
    "FROM assignment_documents d JOIN lab_assignment_access a ON a.assignment_id = d.assignment_id";

#[derive(sqlx::FromRow)]
pub(crate) struct Head {
    pub sequence: i64,
    pub assignment_id: String,
    pub owner_id: String,
    pub revision: i64,
    pub published_revision: Option<i64>,
    pub published: bool,
    pub feedback_policy: String,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(sqlx::FromRow)]
pub(crate) struct ListedHead {
    #[sqlx(flatten)]
    pub head: Head,
    pub title: Option<String>,
    pub graph_version: Option<String>,
}

pub(crate) enum InsertError {
    Exists,
    Database(DbError),
}

impl From<DbError> for InsertError {
    fn from(error: DbError) -> Self {
        Self::Database(error)
    }
}

fn query_failed(_: sqlx::Error) -> DbError {
    DbError::QueryFailed
}

pub(crate) async fn insert(
    tx: &mut WriteTx,
    id: &str,
    definition: &Value,
    author: &str,
    time: f64,
) -> Result<(), InsertError> {
    tx_execute!(
        tx,
        "INSERT INTO lab_assignments (assignment_id, payload) VALUES ($1, $2)",
        id,
        Json(definition),
    )
    .map_err(|error| {
        if error
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation())
        {
            InsertError::Exists
        } else {
            InsertError::Database(query_failed(error))
        }
    })?;
    tx_execute!(
        tx,
        "INSERT INTO lab_assignment_access (assignment_id, owner_id, published, feedback_policy)
         VALUES ($1, $2, FALSE, 'observed_only')",
        id,
        author,
    )
    .map_err(query_failed)?;
    insert_revision(tx, id, 1, definition, author, time).await?;
    tx_execute!(
        tx,
        "INSERT INTO assignment_documents
             (assignment_id, revision, published_revision, created_at, updated_at)
         VALUES ($1, 1, NULL, $2, $2)",
        id,
        time,
    )
    .map_err(query_failed)?;
    Ok(())
}

pub(crate) async fn head(tx: &mut WriteTx, id: &str, lock: bool) -> Result<Option<Head>, DbError> {
    let suffix = if lock && tx.is_postgres() {
        " FOR UPDATE OF d, a"
    } else {
        ""
    };
    let sql = format!("SELECT {HEAD_COLUMNS} {HEAD_JOIN} WHERE d.assignment_id = $1{suffix}");
    tx_query!(tx, query_as, fetch_optional, &sql, id).map_err(query_failed)
}

pub(crate) async fn list_authoring_heads(
    tx: &mut WriteTx,
    owner: &str,
    include_other_owners: bool,
    definition_version: &str,
    after: i64,
    limit: i64,
) -> Result<Vec<ListedHead>, DbError> {
    let (title, version, graph) = if tx.is_postgres() {
        (
            "r.definition->>'title'",
            "r.definition->>'schema_version'",
            "r.definition->'reference_design_graph'->>'schema_version'",
        )
    } else {
        (
            "json_extract(r.definition, '$.title')",
            "json_extract(r.definition, '$.schema_version')",
            "json_extract(r.definition, '$.reference_design_graph.schema_version')",
        )
    };
    let sql = format!(
        "SELECT {HEAD_COLUMNS}, {title} AS title, {graph} AS graph_version {HEAD_JOIN}
         JOIN assignment_revisions r ON r.assignment_id = d.assignment_id AND r.revision = d.revision
         WHERE d.sequence > $1 AND ($2 OR a.owner_id = $3) AND ({version}) = $4
         ORDER BY d.sequence LIMIT $5"
    );
    tx_query!(
        tx,
        query_as,
        fetch_all,
        &sql,
        after,
        include_other_owners,
        owner,
        definition_version,
        limit,
    )
    .map_err(query_failed)
}

pub(crate) async fn list_heads(tx: &mut WriteTx) -> Result<Vec<Head>, DbError> {
    let sql = format!("SELECT {HEAD_COLUMNS} {HEAD_JOIN} ORDER BY d.assignment_id");
    tx_query!(tx, query_as, fetch_all, &sql).map_err(query_failed)
}

pub(crate) async fn definition(
    tx: &mut WriteTx,
    id: &str,
    revision: i64,
) -> Result<Option<Value>, DbError> {
    let value: Option<Json<Value>> = tx_query!(
        tx,
        query_scalar,
        fetch_optional,
        "SELECT definition FROM assignment_revisions WHERE assignment_id = $1 AND revision = $2",
        id,
        revision,
    )
    .map_err(query_failed)?;
    Ok(value.map(|Json(value)| value))
}

pub(crate) async fn advance_head(
    tx: &mut WriteTx,
    id: &str,
    expected: i64,
    revision: i64,
    published_revision: Option<i64>,
    time: f64,
) -> Result<bool, DbError> {
    let matched: Option<i64> =
        tx_query!(
        tx, query_scalar, fetch_optional,
        "UPDATE assignment_documents SET revision = $1, published_revision = $2, updated_at = $3
         WHERE assignment_id = $4 AND revision = $5 RETURNING revision",
        revision, published_revision, time, id, expected,
    )
        .map_err(query_failed)?;
    Ok(matched.is_some())
}

pub(crate) async fn insert_revision(
    tx: &mut WriteTx,
    id: &str,
    revision: i64,
    definition: &Value,
    author: &str,
    time: f64,
) -> Result<(), DbError> {
    tx_execute!(
        tx,
        "INSERT INTO assignment_revisions (assignment_id, revision, definition, saved_by, saved_at)
         VALUES ($1, $2, $3, $4, $5)",
        id,
        revision,
        Json(definition),
        author,
        time,
    )
    .map_err(query_failed)?;
    Ok(())
}

pub(crate) async fn update_publication(
    tx: &mut WriteTx,
    id: &str,
    policy: &str,
    published_definition: Option<&Value>,
) -> Result<(), DbError> {
    tx_execute!(
        tx,
        "UPDATE lab_assignment_access SET published = $1, feedback_policy = $2 WHERE assignment_id = $3",
        published_definition.is_some(), policy, id,
    )
    .map_err(query_failed)?;
    if let Some(definition) = published_definition {
        tx_execute!(
            tx,
            "UPDATE lab_assignments SET payload = $1 WHERE assignment_id = $2",
            Json(definition),
            id,
        )
        .map_err(query_failed)?;
    }
    Ok(())
}
