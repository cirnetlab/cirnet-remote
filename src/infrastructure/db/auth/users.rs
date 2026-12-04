use super::{AuthRepository, AuthWriteError, DbError, WriteTx};
use crate::db::write::{tx_execute, tx_query};

#[derive(sqlx::FromRow)]
pub(crate) struct UserRecord {
    pub(crate) principal_id: String,
    pub(crate) username: String,
    pub(crate) display_name: String,
    pub(crate) role: String,
    pub(crate) active: bool,
}

#[derive(sqlx::FromRow)]
pub(crate) struct UserCredentials {
    #[sqlx(flatten)]
    pub(crate) user: UserRecord,
    pub(crate) auth_revision: i32,
    pub(crate) password_hash: String,
}

#[derive(sqlx::FromRow)]
pub(crate) struct UserAccess {
    pub(crate) role: String,
    pub(crate) active: bool,
}

pub(crate) struct NewUser<'a> {
    pub(crate) principal_id: &'a str,
    pub(crate) username: &'a str,
    pub(crate) username_key: &'a str,
    pub(crate) display_name: &'a str,
    pub(crate) role: &'a str,
    pub(crate) password_hash: &'a str,
    pub(crate) created_at: f64,
}

impl AuthRepository {
    pub(crate) async fn admin_exists(tx: &mut WriteTx) -> Result<bool, DbError> {
        let admin: Option<String> = tx_query!(
            tx,
            query_scalar,
            fetch_optional,
            "SELECT principal_id FROM auth_users WHERE role = 'ADMIN' LIMIT 1"
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(admin.is_some())
    }

    pub(crate) async fn active_admin_count(tx: &mut WriteTx) -> Result<i64, DbError> {
        tx_query!(
            tx,
            query_scalar,
            fetch_one,
            "SELECT COUNT(*) FROM auth_users WHERE role = 'ADMIN' AND active = TRUE"
        )
        .map_err(|_| DbError::QueryFailed)
    }

    pub(crate) async fn list_users(tx: &mut WriteTx) -> Result<Vec<UserRecord>, DbError> {
        tx_query!(
            tx,
            query_as,
            fetch_all,
            "SELECT principal_id, username, display_name, role, active
             FROM auth_users ORDER BY username_key"
        )
        .map_err(|_| DbError::QueryFailed)
    }

    pub(crate) async fn insert_user(
        tx: &mut WriteTx,
        user: NewUser<'_>,
    ) -> Result<(), AuthWriteError> {
        tx_execute!(
            tx,
            "INSERT INTO auth_principals(principal_id, kind, created_at)
            VALUES ($1, 'USER', $2)",
            user.principal_id,
            user.created_at
        )?;
        tx_execute!(
            tx,
            "INSERT INTO auth_users(principal_id, username, username_key, display_name,
            password_hash, role, active, auth_revision) VALUES ($1, $2, $3, $4, $5, $6, TRUE, 0)",
            user.principal_id,
            user.username,
            user.username_key,
            user.display_name,
            user.password_hash,
            user.role
        )?;
        Ok(())
    }

    pub(crate) async fn user_by_username(
        tx: &mut WriteTx,
        key: &str,
    ) -> Result<Option<UserCredentials>, DbError> {
        tx_query!(
            tx,
            query_as,
            fetch_optional,
            "SELECT principal_id, username, display_name, role, active, auth_revision, password_hash
             FROM auth_users WHERE username_key = $1",
            key
        )
        .map_err(|_| DbError::QueryFailed)
    }

    pub(crate) async fn user_by_id(
        tx: &mut WriteTx,
        principal_id: &str,
    ) -> Result<Option<UserCredentials>, DbError> {
        tx_query!(
            tx,
            query_as,
            fetch_optional,
            "SELECT principal_id, username, display_name, role, active, auth_revision, password_hash
             FROM auth_users WHERE principal_id = $1",
            principal_id
        )
        .map_err(|_| DbError::QueryFailed)
    }

    pub(crate) async fn user_access(
        tx: &mut WriteTx,
        principal_id: &str,
    ) -> Result<Option<UserAccess>, DbError> {
        tx_query!(
            tx,
            query_as,
            fetch_optional,
            "SELECT role, active FROM auth_users WHERE principal_id = $1",
            principal_id
        )
        .map_err(|_| DbError::QueryFailed)
    }

    pub(crate) async fn update_user_access(
        tx: &mut WriteTx,
        principal_id: &str,
        role: &str,
        active: bool,
    ) -> Result<Vec<String>, DbError> {
        let revoked = tx_query!(
            tx,
            query_scalar,
            fetch_all,
            "SELECT session_id FROM auth_sessions WHERE principal_id = $1 AND revoked = FALSE",
            principal_id
        )
        .map_err(|_| DbError::QueryFailed)?;
        Self::revoke_principal_sessions(tx, principal_id).await?;
        tx_execute!(
            tx,
            "UPDATE auth_users SET role = $1, active = $2, auth_revision = auth_revision + 1
            WHERE principal_id = $3",
            role,
            active,
            principal_id
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(revoked)
    }

    pub(crate) async fn update_password_hash(
        tx: &mut WriteTx,
        principal_id: &str,
        hash: &str,
    ) -> Result<(), DbError> {
        tx_execute!(
            tx,
            "UPDATE auth_users SET password_hash = $1 WHERE principal_id = $2",
            hash,
            principal_id
        )
        .map_err(|_| DbError::QueryFailed)?;
        Ok(())
    }

    pub(crate) async fn user_revision(
        tx: &mut WriteTx,
        principal_id: Option<&str>,
    ) -> Result<Option<i32>, DbError> {
        tx_query!(
            tx,
            query_scalar,
            fetch_optional,
            "SELECT auth_revision FROM auth_users WHERE principal_id = $1",
            principal_id
        )
        .map_err(|_| DbError::QueryFailed)
    }
}
