use super::*;
use crate::db::auth::{AuthWriteError, NewUser, UserRecord};
use uuid::Uuid;

impl From<UserRecord> for UserView {
    fn from(row: UserRecord) -> Self {
        Self {
            principal_id: row.principal_id,
            username: row.username,
            display_name: row.display_name,
            role: row.role,
            active: row.active,
        }
    }
}

impl AuthService {
    pub async fn bootstrap_admin(
        &self,
        username: &str,
        password: &str,
        display_name: Option<&str>,
    ) -> Result<UserView> {
        let mut tx = self.begin().await?;
        if AuthRepository::admin_exists(&mut tx)
            .await
            .map_err(unavailable)?
        {
            return Err(ApiError::new("BOOTSTRAP_ALREADY_COMPLETE", 409));
        }
        let display = credentials(username, password, "ADMIN", display_name)?;
        let owned_password = password.to_owned();
        let hash = password_job(move || password_hash(&owned_password)).await?;
        let user = insert_user(&mut tx, None, username, "ADMIN", display, &hash).await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(user)
    }

    pub async fn create_user(
        &self,
        actor: &SessionContext,
        username: &str,
        password: &str,
        role: &str,
        display_name: Option<&str>,
    ) -> Result<UserView> {
        self.require_admin(actor).await?;
        let display = credentials(username, password, role, display_name)?;
        let owned_password = password.to_owned();
        let hash = password_job(move || password_hash(&owned_password)).await?;
        let mut tx = self.begin().await?;
        let actor = self.locked_context(&mut tx, &actor.session_id).await?;
        admin(&actor)?;
        let user = insert_user(
            &mut tx,
            actor.principal_id.as_deref(),
            username,
            role,
            display,
            &hash,
        )
        .await?;
        tx.commit().await.map_err(unavailable)?;
        Ok(user)
    }

    pub async fn list_users(&self, actor: &SessionContext) -> Result<Vec<UserView>> {
        if !actor.authenticated {
            return Err(ApiError::new("FORBIDDEN", 403));
        }
        let mut tx = self.begin().await?;
        self.live_context(&mut tx, &actor.session_id).await?;
        admin(actor)?;
        let rows = AuthRepository::list_users(&mut tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(rows.into_iter().map(UserView::from).collect())
    }

    pub async fn update_user(
        &self,
        actor: &SessionContext,
        principal_id: &str,
        changes: &Value,
    ) -> Result<UserChange> {
        self.require_admin(actor).await?;
        let invalid = || ApiError::new("INVALID_USER_UPDATE", 422);
        let fields = changes
            .as_object()
            .filter(|fields| {
                !fields.is_empty()
                    && fields
                        .keys()
                        .all(|key| matches!(key.as_str(), "role" | "active"))
            })
            .ok_or_else(invalid)?;
        let new_role = fields
            .get("role")
            .map(|value| {
                value
                    .as_str()
                    .filter(|role| ROLES.contains(role))
                    .ok_or_else(|| ApiError::new("INVALID_ROLE", 422))
            })
            .transpose()?;
        let new_active = fields
            .get("active")
            .map(|value| value.as_bool().ok_or_else(invalid))
            .transpose()?;
        let mut tx = self.begin().await?;
        let actor = self.locked_context(&mut tx, &actor.session_id).await?;
        admin(&actor)?;
        let user = AuthRepository::user_by_id(&mut tx, principal_id)
            .await
            .map_err(unavailable)?
            .ok_or_else(|| ApiError::new("USER_NOT_FOUND", 404))?
            .user;
        let role = new_role.unwrap_or(&user.role);
        let active = new_active.unwrap_or(user.active);
        if user.role == "ADMIN" && user.active && (role != "ADMIN" || !active) {
            let admins = AuthRepository::active_admin_count(&mut tx)
                .await
                .map_err(unavailable)?;
            if admins <= 1 {
                return Err(ApiError::new("LAST_ADMIN_REQUIRED", 409));
            }
        }
        let revoked = AuthRepository::update_user_access(&mut tx, principal_id, role, active)
            .await
            .map_err(unavailable)?;
        audit(
            &mut tx,
            actor.principal_id.as_deref(),
            "USER_UPDATED",
            principal_id,
        )
        .await?;
        let role = role.to_owned();
        let mut view = UserView::from(user);
        view.active = active;
        view.role = role;
        tx.commit().await.map_err(unavailable)?;
        Ok(UserChange {
            user: view,
            revoked_session_ids: revoked,
        })
    }

    async fn require_admin(&self, actor: &SessionContext) -> Result<()> {
        if !actor.authenticated {
            return Err(ApiError::new("FORBIDDEN", 403));
        }
        let mut tx = self.begin().await?;
        self.live_context(&mut tx, &actor.session_id).await?;
        admin(actor)?;
        tx.commit().await.map_err(unavailable)
    }
}

fn admin(actor: &SessionContext) -> Result<()> {
    if !actor.authenticated || actor.role != "ADMIN" {
        return Err(ApiError::new("FORBIDDEN", 403));
    }
    Ok(())
}

fn credentials<'a>(
    username: &'a str,
    password: &str,
    role: &str,
    display_name: Option<&'a str>,
) -> Result<&'a str> {
    let mut bytes = username.bytes();
    if !(3..=64).contains(&username.len())
        || !bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        || !bytes.all(|value| value.is_ascii_alphanumeric() || b"_.@-".contains(&value))
    {
        return Err(ApiError::new("INVALID_USERNAME", 422));
    }
    if !(12..=1024).contains(&password.chars().count()) {
        return Err(ApiError::new("INVALID_PASSWORD", 422));
    }
    if !ROLES.contains(&role) {
        return Err(ApiError::new("INVALID_ROLE", 422));
    }
    let display = display_name
        .filter(|name| !name.is_empty())
        .unwrap_or(username);
    if display.chars().count() > 128 {
        return Err(ApiError::new("INVALID_DISPLAY_NAME", 422));
    }
    Ok(display)
}

async fn insert_user(
    tx: &mut WriteTx,
    actor: Option<&str>,
    username: &str,
    role: &str,
    display: &str,
    hash: &str,
) -> Result<UserView> {
    let principal_id = Uuid::new_v4().simple().to_string();
    let created_at = now()?;
    let username_key = username.to_ascii_lowercase();
    AuthRepository::insert_user(
        tx,
        NewUser {
            principal_id: &principal_id,
            username,
            username_key: &username_key,
            display_name: display,
            role,
            password_hash: hash,
            created_at,
        },
    )
    .await
    .map_err(|error| match error {
        AuthWriteError::IntegrityConflict => ApiError::new("USERNAME_EXISTS", 409),
        AuthWriteError::Database => unavailable(error),
    })?;
    audit(tx, actor, "USER_CREATED", &principal_id).await?;
    Ok(UserView {
        principal_id,
        username: username.to_owned(),
        display_name: display.to_owned(),
        role: role.to_owned(),
        active: true,
    })
}
