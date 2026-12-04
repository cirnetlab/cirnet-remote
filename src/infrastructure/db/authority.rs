//! Remote ownership policy for the exact database being controlled.
use std::time::Duration;

use cirnet_database::lock::{DatabaseLock, LockError, LockSpec};

const SCHEDULER_LOCK: LockSpec = LockSpec {
    postgres_key: 0x4349_524e_4554_0001,
    sqlite_suffix: ".cirnet-scheduler.lock",
    deadline: Duration::from_secs(3),
};

#[derive(Debug, thiserror::Error)]
pub enum AuthorityError {
    #[error("Unsupported scheduler authority database URL")]
    InvalidUrl,
    #[error("A scheduler already holds database authority")]
    Busy,
    #[error("Unsafe database or scheduler lock file identity")]
    UnsafeIdentity,
    #[error("Scheduler authority unavailable")]
    Unavailable,
    #[error("Scheduler authority was lost")]
    Lost,
}

pub struct SchedulerAuthority(DatabaseLock);

impl SchedulerAuthority {
    /// Acquire before recovery and hold through the final admission/worker drain.
    /// An old Python scheduler must relinquish Hardware access independently.
    pub async fn acquire(database_url: &str) -> Result<Self, AuthorityError> {
        DatabaseLock::acquire(database_url, SCHEDULER_LOCK)
            .await
            .map(Self)
            .map_err(Into::into)
    }

    /// Check the original lock before sending Hardware mutations other than
    /// safety cleanup. A failed proof is sticky and never opens a new session.
    pub async fn check(&self) -> Result<(), AuthorityError> {
        self.0.check().await.map_err(Into::into)
    }

    pub fn is_lost(&self) -> bool {
        self.0.is_lost()
    }
}

impl From<LockError> for AuthorityError {
    fn from(error: LockError) -> Self {
        match error {
            LockError::InvalidUrl => Self::InvalidUrl,
            LockError::Busy => Self::Busy,
            LockError::UnsafeIdentity => Self::UnsafeIdentity,
            LockError::Unavailable => Self::Unavailable,
            LockError::Lost => Self::Lost,
        }
    }
}
