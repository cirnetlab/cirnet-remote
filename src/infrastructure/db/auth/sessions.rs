use serde_json::Value;
use sqlx::types::Json;

use super::{AuthRepository, AuthWriteError, DbError, WriteTx};
use crate::db::write::{tx_execute, tx_query};

pub(crate) struct NewSession<'a> {
    pub(crate) id: &'a str,
    pub(crate) token_hash: &'a str,
    pub(crate) principal: Option<&'a str>,
    pub(crate) csrf_token: &'a str,
    pub(crate) expires_at: f64,
    pub(crate) auth_revision: i32,
    pub(crate) claimable_guest: Option<&'a str>,
}

impl AuthRepository {
    pub(crate) async fn legacy_session_expiry(
        tx: &mut WriteTx,
        cookie: &str,
    ) -> Result<Option<f64>, DbError> {
        tx_query!(
            tx,
            query_scalar,
            fetch_optional,
            "SELECT expires_at FROM lab_sessions WHERE session_id = $1",
            cookie
        )
        .map_err(|_| DbError::QueryFailed)
    }

    pub(crate) async fn adopt_legacy_guest(
        tx: &mut WriteTx,
        id: &str,
        now: f64,
    ) -> Result<(), DbError> {
        tx_execute!(
            tx,
            "INSERT INTO auth_principals(principal_id, kind, created_at)
            VALUES ($1, 'GUEST', $2) ON CONFLICT(principal_id) DO NOTHING",
            id,
            now
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(())
    }

    pub(crate) async fn consume_legacy_session(
        tx: &mut WriteTx,
        id: &str,
        now: f64,
    ) -> Result<bool, DbError> {
        let consumed = tx_execute!(
            tx,
            "DELETE FROM lab_sessions WHERE session_id = $1 AND expires_at > $2",
            id,
            now
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(consumed == 1)
    }

    pub(crate) async fn create_guest(
        tx: &mut WriteTx,
        id: &str,
        created_at: f64,
    ) -> Result<(), DbError> {
        tx_execute!(
            tx,
            "INSERT INTO auth_principals(principal_id, kind, created_at)
            VALUES ($1, 'GUEST', $2)",
            id,
            created_at
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(())
    }

    pub(crate) async fn insert_session(
        tx: &mut WriteTx,
        session: NewSession<'_>,
    ) -> Result<(), DbError> {
        tx_execute!(
            tx,
            "INSERT INTO auth_sessions(session_id, token_hash, principal_id, csrf_token,
            expires_at, revoked, auth_revision, claimable_guest_id)
            VALUES ($1, $2, $3, $4, $5, FALSE, $6, $7)",
            session.id,
            session.token_hash,
            session.principal,
            session.csrf_token,
            session.expires_at,
            session.auth_revision,
            session.claimable_guest
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(())
    }

    pub(crate) async fn consume_session(
        tx: &mut WriteTx,
        id: &str,
        now: f64,
    ) -> Result<bool, DbError> {
        let consumed = tx_execute!(
            tx,
            "UPDATE auth_sessions SET revoked = TRUE
            WHERE session_id = $1 AND revoked = FALSE AND expires_at > $2",
            id,
            now
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(consumed == 1)
    }

    pub(super) async fn revoke_principal_sessions(
        tx: &mut WriteTx,
        principal: &str,
    ) -> Result<(), DbError> {
        tx_execute!(
            tx,
            "UPDATE auth_sessions SET revoked = TRUE WHERE principal_id = $1",
            principal
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(())
    }

    pub(crate) async fn revoke_guest_sessions(
        tx: &mut WriteTx,
        guest: &str,
        session: &str,
    ) -> Result<Vec<String>, DbError> {
        let revoked = tx_query!(
            tx,
            query_scalar,
            fetch_all,
            "SELECT session_id FROM auth_sessions WHERE principal_id = $1 OR session_id = $2",
            guest,
            session
        )
        .map_err(|_| DbError::QueryFailed)?;
        Self::revoke_principal_sessions(tx, guest).await?;
        Ok(revoked)
    }

    /// Lock the experiment parents before inspecting leases owned by the guest.
    /// The caller already holds the session fence in this transaction.
    pub(crate) async fn guest_experiments_have_leases(
        tx: &mut WriteTx,
        guest: &str,
    ) -> Result<bool, DbError> {
        tx_execute!(
            tx,
            "UPDATE lab_experiments SET owner_id = owner_id WHERE owner_id = $1",
            guest
        )
        .map_err(|_| DbError::QueryFailed)?;
        tx_query!(
            tx,
            query_scalar,
            fetch_one,
            "SELECT EXISTS(SELECT 1 FROM lab_leases AS l JOIN lab_experiments AS e
                ON e.experiment_id = l.experiment_id WHERE e.owner_id = $1)",
            guest
        )
        .map_err(|_| DbError::QueryFailed)
    }

    pub(crate) async fn guest_experiment_states(
        tx: &mut WriteTx,
        guest: &str,
    ) -> Result<Vec<Option<String>>, DbError> {
        let rows: Vec<Json<Value>> = tx_query!(
            tx,
            query_scalar,
            fetch_all,
            "SELECT payload FROM lab_experiments WHERE owner_id = $1",
            guest
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(rows
            .into_iter()
            .map(|row| row["state"].as_str().map(str::to_owned))
            .collect())
    }

    pub(crate) async fn transfer_guest_ownership(
        tx: &mut WriteTx,
        guest: &str,
        owner: &str,
    ) -> Result<(), AuthWriteError> {
        tx_execute!(
            tx,
            "UPDATE lab_operations SET owner_id = $1 WHERE owner_id = $2",
            owner,
            guest
        )?;
        tx_execute!(
            tx,
            "UPDATE lab_experiments SET owner_id = $1 WHERE owner_id = $2",
            owner,
            guest
        )?;
        // The composite foreign key updates document ownership. Saved revision
        // authors and sealed capture/payload bytes are historical evidence.
        tx_execute!(
            tx,
            "UPDATE projects SET owner_id = $1 WHERE owner_id = $2",
            owner,
            guest
        )?;
        Ok(())
    }
}
