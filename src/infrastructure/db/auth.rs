//! SQL persistence for Remote authentication and guest ownership transfer.
mod rates;
mod sessions;
mod users;

use super::{
    Db, DbError, WriteDb, WriteTx,
    write::{Tx, tx_execute},
};

pub(crate) use sessions::NewSession;
pub(crate) use users::{NewUser, UserRecord};

const AUTH_LOCK: i64 = i64::from_be_bytes(*b"CIRNETAU");

#[derive(Clone)]
pub(crate) struct AuthRepository {
    db: WriteDb,
}

#[derive(Debug)]
pub(crate) enum AuthWriteError {
    Database,
    IntegrityConflict,
}

impl From<sqlx::Error> for AuthWriteError {
    fn from(error: sqlx::Error) -> Self {
        use sqlx::error::ErrorKind;

        if error.as_database_error().is_some_and(|error| {
            matches!(
                error.kind(),
                ErrorKind::UniqueViolation
                    | ErrorKind::ForeignKeyViolation
                    | ErrorKind::NotNullViolation
                    | ErrorKind::CheckViolation
            )
        }) {
            Self::IntegrityConflict
        } else {
            Self::Database
        }
    }
}

impl AuthRepository {
    pub(crate) fn new(db: WriteDb) -> Self {
        Self { db }
    }

    pub(crate) fn reads(&self) -> Db {
        self.db.reads()
    }

    pub(crate) async fn begin(&self) -> Result<WriteTx, DbError> {
        let mut tx = self.db.begin().await?;
        // SQLite starts with a writer lock. PostgreSQL serializes global auth
        // predicates independently of the same-transaction session and parent fences.
        if let Tx::Postgres(connection) = tx.connection() {
            sqlx::query("SELECT pg_advisory_xact_lock($1)")
                .bind(AUTH_LOCK)
                .execute(connection)
                .await
                .map_err(|_| DbError::QueryFailed)?;
        }
        Ok(tx)
    }

    pub(crate) async fn audit(
        tx: &mut WriteTx,
        occurred_at: f64,
        actor: Option<&str>,
        action: &str,
        subject: &str,
    ) -> Result<(), DbError> {
        insert_audit_record(tx, occurred_at, actor, action, subject)
            .await
            .map_err(|_| DbError::QueryFailed)
    }
}

pub(super) async fn insert_audit_record(
    tx: &mut WriteTx,
    occurred_at: f64,
    actor: Option<&str>,
    action: &str,
    subject: &str,
) -> Result<(), sqlx::Error> {
    tx_execute!(
        tx,
        "INSERT INTO auth_audit(occurred_at, actor_id, action, subject_id)
                     VALUES ($1, $2, $3, $4)",
        occurred_at,
        actor,
        action,
        subject
    )?;
    Ok(())
}
