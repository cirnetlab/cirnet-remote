//! Typed project and circuit persistence on the caller's transaction.
use serde_json::Value;
use sqlx::types::Json;

use super::auth::insert_audit_record;
use super::write::{tx_execute, tx_query};
use super::{CircuitRow, ProjectRow, WriteTx};

const PROJECT_COLUMNS: &str = "CAST(sequence AS BIGINT) AS sequence, project_id, owner_id, name,
    description, created_at, updated_at, revision, deleted";
const CIRCUIT_COLUMNS: &str =
    "CAST(sequence AS BIGINT) AS sequence, document_id, project_id, owner_id,
    name, graph_schema_version, created_at, updated_at, revision, deleted";

pub(crate) enum WriteError {
    ResourceConflict,
    QueryFailed,
}

impl From<sqlx::Error> for WriteError {
    fn from(error: sqlx::Error) -> Self {
        if error
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation() || error.is_foreign_key_violation())
        {
            Self::ResourceConflict
        } else {
            Self::QueryFailed
        }
    }
}

pub(crate) struct RevisionMatch<'a> {
    pub id: &'a str,
    pub owner: &'a str,
    pub base_revision: i64,
    pub max_revision: i64,
}

pub(crate) async fn project_by_id(
    tx: &mut WriteTx,
    id: &str,
    lock: bool,
) -> Result<Option<ProjectRow>, WriteError> {
    let suffix = if lock && tx.is_postgres() {
        " FOR UPDATE"
    } else {
        ""
    };
    let sql = format!("SELECT {PROJECT_COLUMNS} FROM projects WHERE project_id = $1{suffix}");
    Ok(tx_query!(tx, query_as, fetch_optional, &sql, id)?)
}

pub(crate) async fn circuit_by_id(
    tx: &mut WriteTx,
    id: &str,
) -> Result<Option<CircuitRow>, WriteError> {
    let sql = format!("SELECT {CIRCUIT_COLUMNS} FROM circuit_documents WHERE document_id = $1");
    Ok(tx_query!(tx, query_as, fetch_optional, &sql, id)?)
}

pub(crate) async fn insert_project(
    tx: &mut WriteTx,
    id: &str,
    owner: &str,
    name: &str,
    description: &str,
    time: f64,
) -> Result<ProjectRow, WriteError> {
    let sql = format!(
        "INSERT INTO projects (project_id, owner_id, name, description, created_at, updated_at, revision, deleted)
         VALUES ($1, $2, $3, $4, $5, $5, 1, FALSE) RETURNING {PROJECT_COLUMNS}"
    );
    Ok(tx_query!(
        tx,
        query_as,
        fetch_one,
        &sql,
        id,
        owner,
        name,
        description,
        time,
    )?)
}

pub(crate) async fn update_project(
    tx: &mut WriteTx,
    expected: RevisionMatch<'_>,
    name: Option<&str>,
    description: Option<&str>,
    time: f64,
) -> Result<Option<ProjectRow>, WriteError> {
    let sql = format!(
        "UPDATE projects SET name = COALESCE($1, name), description = COALESCE($2, description),
         revision = revision + 1, updated_at = $3
         WHERE project_id = $4 AND owner_id = $5 AND deleted = FALSE AND revision = $6
         AND revision < $7 RETURNING {PROJECT_COLUMNS}"
    );
    Ok(tx_query!(
        tx,
        query_as,
        fetch_optional,
        &sql,
        name,
        description,
        time,
        expected.id,
        expected.owner,
        expected.base_revision,
        expected.max_revision,
    )?)
}

pub(crate) async fn delete_project(
    tx: &mut WriteTx,
    expected: RevisionMatch<'_>,
    time: f64,
) -> Result<Option<i64>, WriteError> {
    Ok(tx_query!(
        tx,
        query_scalar,
        fetch_optional,
        "UPDATE projects SET deleted = TRUE, revision = revision + 1, updated_at = $1
         WHERE project_id = $2 AND owner_id = $3 AND deleted = FALSE AND revision = $4
         AND revision < $5 RETURNING revision",
        time,
        expected.id,
        expected.owner,
        expected.base_revision,
        expected.max_revision,
    )?)
}

/// Returns whether every active circuit could be deleted within the revision cap.
pub(crate) async fn delete_project_circuits(
    tx: &mut WriteTx,
    project: &str,
    max_revision: i64,
    time: f64,
) -> Result<bool, WriteError> {
    tx_execute!(
        tx,
        "UPDATE circuit_documents SET deleted = TRUE, revision = revision + 1, updated_at = $1
         WHERE project_id = $2 AND deleted = FALSE AND revision < $3",
        time,
        project,
        max_revision,
    )?;
    let remaining: Option<String> = tx_query!(
        tx,
        query_scalar,
        fetch_optional,
        "SELECT document_id FROM circuit_documents WHERE project_id = $1 AND deleted = FALSE LIMIT 1",
        project,
    )?;
    Ok(remaining.is_none())
}

pub(crate) async fn insert_circuit(
    tx: &mut WriteTx,
    id: &str,
    project: &str,
    owner: &str,
    name: &str,
    schema_version: &str,
    time: f64,
) -> Result<Option<CircuitRow>, WriteError> {
    let sql = format!(
        "INSERT INTO circuit_documents
             (document_id, project_id, owner_id, name, graph_schema_version, created_at, updated_at, revision, deleted)
         SELECT $1, $2, $3, $4, $5, $6, $6, 1, FALSE FROM projects
         WHERE project_id = $2 AND owner_id = $3 AND deleted = FALSE RETURNING {CIRCUIT_COLUMNS}"
    );
    Ok(tx_query!(
        tx,
        query_as,
        fetch_optional,
        &sql,
        id,
        project,
        owner,
        name,
        schema_version,
        time,
    )?)
}

pub(crate) async fn update_circuit(
    tx: &mut WriteTx,
    expected: RevisionMatch<'_>,
    name: &str,
    schema_version: &str,
    time: f64,
) -> Result<Option<CircuitRow>, WriteError> {
    let sql = format!(
        "UPDATE circuit_documents SET name = $1, graph_schema_version = $2,
         revision = revision + 1, updated_at = $3
         WHERE document_id = $4 AND owner_id = $5 AND deleted = FALSE AND revision = $6
         AND revision < $7 RETURNING {CIRCUIT_COLUMNS}"
    );
    Ok(tx_query!(
        tx,
        query_as,
        fetch_optional,
        &sql,
        name,
        schema_version,
        time,
        expected.id,
        expected.owner,
        expected.base_revision,
        expected.max_revision,
    )?)
}

pub(crate) async fn delete_circuit(
    tx: &mut WriteTx,
    expected: RevisionMatch<'_>,
    time: f64,
) -> Result<Option<i64>, WriteError> {
    Ok(tx_query!(
        tx,
        query_scalar,
        fetch_optional,
        "UPDATE circuit_documents SET deleted = TRUE, revision = revision + 1, updated_at = $1
         WHERE document_id = $2 AND owner_id = $3 AND deleted = FALSE AND revision = $4
         AND revision < $5 RETURNING revision",
        time,
        expected.id,
        expected.owner,
        expected.base_revision,
        expected.max_revision,
    )?)
}

pub(crate) async fn insert_circuit_revision(
    tx: &mut WriteTx,
    owner: &str,
    row: &CircuitRow,
    graph: &Value,
) -> Result<(), WriteError> {
    tx_execute!(
        tx,
        "INSERT INTO circuit_revisions
             (document_id, revision, name, graph_schema_version, graph, saved_by, saved_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        &row.document_id,
        row.revision,
        &row.name,
        &row.graph_schema_version,
        Json(graph),
        owner,
        row.updated_at,
    )?;
    Ok(())
}

pub(crate) async fn audit(
    tx: &mut WriteTx,
    actor: &str,
    action: &str,
    id: &str,
    time: f64,
) -> Result<(), WriteError> {
    insert_audit_record(tx, time, Some(actor), action, id).await?;
    Ok(())
}
