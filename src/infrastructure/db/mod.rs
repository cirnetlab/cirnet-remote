//! Typed queries over an already-migrated Remote read-only data source.
pub use cirnet_database::DbError;
use cirnet_database::Pool;

const REVISION: &str = "0007_auth_maintenance";

#[derive(Clone)]
pub struct Db {
    pool: Pool,
}

#[derive(sqlx::FromRow)]
pub struct SessionRow {
    pub session_id: String,
    pub principal_id: Option<String>,
    pub csrf_token: String,
    pub expires_at: f64,
    pub revoked: bool,
    pub auth_revision: i64,
    pub claimable_guest_id: Option<String>,
    pub user_principal_id: Option<String>,
    pub user_auth_revision: Option<i64>,
    pub active: Option<bool>,
    pub role: Option<String>,
    pub username: Option<String>,
    pub display_name: Option<String>,
}

#[derive(sqlx::FromRow)]
pub struct ProjectRow {
    pub sequence: i64,
    pub project_id: String,
    pub owner_id: String,
    pub name: String,
    pub description: String,
    pub created_at: f64,
    pub updated_at: f64,
    pub revision: i64,
    pub deleted: bool,
}

#[derive(sqlx::FromRow)]
pub struct CircuitRow {
    pub sequence: i64,
    pub document_id: String,
    pub project_id: String,
    pub owner_id: String,
    pub name: String,
    pub graph_schema_version: String,
    pub created_at: f64,
    pub updated_at: f64,
    pub revision: i64,
    pub deleted: bool,
}

#[derive(sqlx::FromRow)]
pub struct CircuitRevisionRow {
    pub document_id: String,
    pub revision: i64,
    pub name: String,
    pub graph_schema_version: String,
    #[sqlx(json)]
    pub graph: serde_json::Value,
    pub saved_by: String,
    pub saved_at: f64,
}

// SQLx checks each backend's encoders and decoders. Only the fixed SQL
// and parameters are shared, without a backend-neutral value conversion.
macro_rules! read_rows {
    ($db:expr, $fetch:ident, $query:expr, $($value:expr),+ $(,)?) => {{
        match &$db.pool {
            Pool::Postgres(pool) => sqlx::query_as($query)$(.bind($value))+.$fetch(pool).await,
            Pool::Sqlite(pool) => sqlx::query_as($query)$(.bind($value))+.$fetch(pool).await,
        }
        .map_err(|_| DbError::QueryFailed)
    }};
}

macro_rules! session_select {
    ($column:literal) => {
        concat!(
            "SELECT s.session_id, s.principal_id, s.csrf_token, s.expires_at, s.revoked,
                    CAST(s.auth_revision AS BIGINT) AS auth_revision, s.claimable_guest_id,
                    u.principal_id AS user_principal_id,
                    CAST(u.auth_revision AS BIGINT) AS user_auth_revision,
                    u.active, u.role, u.username, u.display_name
             FROM auth_sessions AS s
             LEFT JOIN auth_users AS u ON u.principal_id = s.principal_id
             WHERE ",
            $column,
            " = $1"
        )
    };
}
pub(super) use session_select;

impl Db {
    /// Open an existing database at the supported Alembic revision.
    ///
    /// SQLite requires a closed, consistent copy for the lifetime of this
    /// handle. The immutable connection cannot detect external changes.
    pub async fn open_readonly(url: &str) -> Result<Self, DbError> {
        let pool = Pool::open_readonly(url).await?;
        pool.require_alembic_revision(REVISION).await?;
        Ok(Self { pool })
    }

    pub async fn session_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<SessionRow>, DbError> {
        read_rows!(
            self,
            fetch_optional,
            session_select!("s.token_hash"),
            token_hash,
        )
    }

    pub async fn session_by_id(&self, id: &str) -> Result<Option<SessionRow>, DbError> {
        read_rows!(self, fetch_optional, session_select!("s.session_id"), id,)
    }

    pub async fn project_by_id(&self, id: &str) -> Result<Option<ProjectRow>, DbError> {
        read_rows!(
            self,
            fetch_optional,
            "SELECT CAST(sequence AS BIGINT) AS sequence, project_id, owner_id, name,
                    description, created_at, updated_at, revision, deleted
             FROM projects WHERE project_id = $1",
            id,
        )
    }

    pub async fn list_projects(
        &self,
        owner: &str,
        after: i64,
        limit: i64,
    ) -> Result<Vec<ProjectRow>, DbError> {
        read_rows!(
            self,
            fetch_all,
            "SELECT CAST(sequence AS BIGINT) AS sequence, project_id, owner_id, name,
                    description, created_at, updated_at, revision, deleted
             FROM projects WHERE owner_id = $1 AND deleted = FALSE AND sequence > $2
             ORDER BY projects.sequence LIMIT $3",
            owner,
            after,
            limit,
        )
    }

    pub async fn circuit_by_id(&self, id: &str) -> Result<Option<CircuitRow>, DbError> {
        read_rows!(
            self,
            fetch_optional,
            "SELECT CAST(sequence AS BIGINT) AS sequence, document_id, project_id, owner_id,
                    name, graph_schema_version, created_at, updated_at, revision, deleted
             FROM circuit_documents WHERE document_id = $1",
            id,
        )
    }

    pub async fn list_circuits(
        &self,
        owner: &str,
        project: &str,
        after: i64,
        limit: i64,
    ) -> Result<Vec<CircuitRow>, DbError> {
        read_rows!(
            self,
            fetch_all,
            "SELECT CAST(sequence AS BIGINT) AS sequence, document_id, project_id, owner_id,
                    name, graph_schema_version, created_at, updated_at, revision, deleted
             FROM circuit_documents
             WHERE owner_id = $1 AND project_id = $2 AND deleted = FALSE AND sequence > $3
               AND graph_schema_version = '1.3'
             ORDER BY circuit_documents.sequence LIMIT $4",
            owner,
            project,
            after,
            limit,
        )
    }

    pub async fn circuit_revision(
        &self,
        id: &str,
        revision: i64,
    ) -> Result<Option<CircuitRevisionRow>, DbError> {
        read_rows!(
            self,
            fetch_optional,
            "SELECT document_id, revision, name, graph_schema_version, graph, saved_by, saved_at
             FROM circuit_revisions WHERE document_id = $1 AND revision = $2",
            id,
            revision,
        )
    }
}

#[cfg(test)]
mod readonly_tests;

pub(crate) mod write;
pub use write::{WriteDb, WriteTx};

pub(crate) mod assignments;
pub(crate) mod auth;
pub(crate) mod projects;

pub mod migrations;

pub mod runtime;

pub mod authority;
mod stations;
pub(crate) use stations::StationLease;
