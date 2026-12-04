//! Remote compatibility facade for shared live pools and transactions.
use cirnet_database::{TransactionRef, WritePool, WriteTransaction};

use super::{Db, DbError, REVISION, SessionRow};
pub(crate) use cirnet_database::TransactionRef as Tx;

#[derive(Clone)]
pub struct WriteDb {
    pool: WritePool,
}

pub struct WriteTx(WriteTransaction);

// Keep backend-specific bind/decode checks. SQLx errors stay within the crate
// so a domain caller can classify a constraint without exposing driver text.
macro_rules! tx_query {
    ($tx:expr, $query:ident, $fetch:ident, $sql:expr $(, $value:expr)* $(,)?) => {{
        match ($tx).connection() {
            $crate::db::write::Tx::Postgres(tx) => ::sqlx::$query($sql)$(.bind($value))*.$fetch(tx).await,
            $crate::db::write::Tx::Sqlite(tx) => ::sqlx::$query($sql)$(.bind($value))*.$fetch(tx).await,
        }
    }};
}
pub(crate) use tx_query;

macro_rules! tx_execute {
    ($tx:expr, $sql:expr $(, $value:expr)* $(,)?) => {{
        match ($tx).connection() {
            $crate::db::write::Tx::Postgres(tx) => ::sqlx::query($sql)$(.bind($value))*
                .execute(tx).await.map(|result| result.rows_affected()),
            $crate::db::write::Tx::Sqlite(tx) => ::sqlx::query($sql)$(.bind($value))*
                .execute(tx).await.map(|result| result.rows_affected()),
        }
    }};
}
pub(crate) use tx_execute;

impl WriteDb {
    /// Open an already-migrated database. Startup never creates or migrates it.
    pub async fn open_existing(url: &str) -> Result<Self, DbError> {
        let pool = WritePool::open_existing(url).await?;
        pool.reads().require_alembic_revision(REVISION).await?;
        Ok(Self { pool })
    }

    /// Typed reads share the live pool and observe committed mutations.
    pub fn reads(&self) -> Db {
        Db {
            pool: self.pool.reads(),
        }
    }

    pub async fn begin(&self) -> Result<WriteTx, DbError> {
        self.pool.begin().await.map(WriteTx)
    }
}

impl WriteTx {
    pub(crate) fn connection(&mut self) -> TransactionRef<'_> {
        self.0.connection()
    }

    pub(crate) fn is_postgres(&self) -> bool {
        self.0.is_postgres()
    }

    /// Acquire the live session's write fence and read its joined authority
    /// row in this same transaction. The auth layer evaluates the row.
    pub async fn fence_session(
        &mut self,
        id: &str,
        now: f64,
    ) -> Result<Option<SessionRow>, DbError> {
        let matched = tx_execute!(
            self,
            "UPDATE auth_sessions SET auth_revision = auth_revision
             WHERE session_id = $1 AND revoked = FALSE AND expires_at > $2
             RETURNING session_id",
            id,
            now,
        )
        .map_err(|_| DbError::QueryFailed)?;
        if matched == 0 {
            return Ok(None);
        }
        self.session_by_id(id).await
    }

    pub async fn session_by_id(&mut self, id: &str) -> Result<Option<SessionRow>, DbError> {
        tx_query!(
            self,
            query_as,
            fetch_optional,
            super::session_select!("s.session_id"),
            id,
        )
        .map_err(|_| DbError::QueryFailed)
    }

    pub async fn commit(self) -> Result<(), DbError> {
        self.0.commit().await
    }

    pub async fn rollback(self) -> Result<(), DbError> {
        self.0.rollback().await
    }
}
