use super::{AuthRepository, DbError, WriteTx};
use crate::db::write::{tx_execute, tx_query};

pub(crate) struct MaintenanceBatch {
    pub(crate) candidates: Vec<(String, f64)>,
    pub(crate) sessions_removed: u64,
    pub(crate) rate_buckets_removed: u64,
}

impl AuthRepository {
    pub(crate) async fn rate_bucket(
        tx: &mut WriteTx,
        bucket: &str,
    ) -> Result<Option<(f64, i32)>, DbError> {
        tx_query!(
            tx,
            query_as,
            fetch_optional,
            "SELECT window_start, attempts FROM auth_rate_limits WHERE bucket = $1",
            bucket
        )
        .map_err(|_| DbError::QueryFailed)
    }

    pub(crate) async fn increment_rate_bucket(
        tx: &mut WriteTx,
        bucket: &str,
    ) -> Result<(), DbError> {
        tx_execute!(
            tx,
            "UPDATE auth_rate_limits SET attempts = attempts + 1 WHERE bucket = $1",
            bucket
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(())
    }

    pub(crate) async fn reset_rate_bucket(
        tx: &mut WriteTx,
        bucket: &str,
        started: f64,
    ) -> Result<(), DbError> {
        tx_execute!(
            tx,
            "UPDATE auth_rate_limits SET window_start = $1, attempts = 1 WHERE bucket = $2",
            started,
            bucket
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(())
    }

    pub(crate) async fn rate_bucket_capacity_reached(
        tx: &mut WriteTx,
        maximum: i64,
    ) -> Result<bool, DbError> {
        let at_capacity: Option<String> = tx_query!(
            tx,
            query_scalar,
            fetch_optional,
            "SELECT bucket FROM auth_rate_limits LIMIT 1 OFFSET $1",
            maximum - 1
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(at_capacity.is_some())
    }

    pub(crate) async fn insert_rate_bucket(
        tx: &mut WriteTx,
        bucket: &str,
        started: f64,
    ) -> Result<(), DbError> {
        tx_execute!(
            tx,
            "INSERT INTO auth_rate_limits(bucket, window_start, attempts) VALUES ($1, $2, 1)",
            bucket,
            started
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(())
    }

    pub(crate) async fn maintain(
        tx: &mut WriteTx,
        cutoff: f64,
        now: f64,
        bucket_cutoff: f64,
        after: Option<&(f64, String)>,
        batch: i64,
    ) -> Result<MaintenanceBatch, DbError> {
        let (expiry, identity) = match after {
            Some((expiry, identity)) => (Some(*expiry), Some(identity.as_str())),
            None => (None, None),
        };
        let candidates = tx_query!(
            tx,
            query_as,
            fetch_all,
            "SELECT session_id, expires_at FROM auth_sessions WHERE expires_at <= $1
             AND (CAST($2 AS DOUBLE PRECISION) IS NULL OR expires_at > $2
                OR (expires_at = $2 AND session_id > $3))
             ORDER BY expires_at, session_id LIMIT $4",
            cutoff,
            expiry,
            identity,
            batch
        )
        .map_err(|_| DbError::QueryFailed)?;
        // Preserve deterministic read-session tombstones while an original
        // legacy proof could still recreate authority.
        let sessions_removed = tx_execute!(tx,
            "WITH candidates AS (
                SELECT session_id FROM auth_sessions WHERE expires_at <= $1
                AND (CAST($2 AS DOUBLE PRECISION) IS NULL OR expires_at > $2
                    OR (expires_at = $2 AND session_id > $3))
                ORDER BY expires_at, session_id LIMIT $4
            )
            DELETE FROM auth_sessions WHERE session_id IN (SELECT session_id FROM candidates)
                AND NOT EXISTS (SELECT 1 FROM lab_sessions
                    WHERE lab_sessions.session_id = auth_sessions.principal_id AND lab_sessions.expires_at > $5)",
            cutoff, expiry, identity, batch, now).map_err(|_| DbError::QueryFailed)?;
        let rate_buckets_removed = tx_execute!(
            tx,
            "DELETE FROM auth_rate_limits WHERE bucket IN (
                SELECT bucket FROM auth_rate_limits WHERE window_start <= $1
                ORDER BY window_start, bucket LIMIT $2)",
            bucket_cutoff,
            batch
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(MaintenanceBatch {
            candidates,
            sessions_removed,
            rate_buckets_removed,
        })
    }
}
