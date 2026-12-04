use super::*;

const MAX_BUCKETS: i64 = 10_000;
const LEGACY_BUCKET_SECONDS: f64 = 86_400.0;

impl AuthService {
    pub async fn admit_bootstrap(&self, client_address: &str) -> Result<()> {
        self.admit(
            &format!("bootstrap:{}", token_hash(client_address)),
            self.config.bootstrap_limit,
            60.0,
        )
        .await
    }

    pub(super) async fn admit(&self, bucket: &str, limit: usize, window: f64) -> Result<()> {
        let mut tx = self.begin().await?;
        let now = now()?;
        let row = AuthRepository::rate_bucket(&mut tx, bucket)
            .await
            .map_err(unavailable)?;
        if let Some((started, attempts)) = row {
            if started > now - window {
                if attempts as usize >= limit {
                    return Err(ApiError::new("RATE_LIMITED", 429));
                }
                AuthRepository::increment_rate_bucket(&mut tx, bucket)
                    .await
                    .map_err(unavailable)?;
            } else {
                AuthRepository::reset_rate_bucket(&mut tx, bucket, now)
                    .await
                    .map_err(unavailable)?;
            }
        } else {
            if AuthRepository::rate_bucket_capacity_reached(&mut tx, MAX_BUCKETS)
                .await
                .map_err(unavailable)?
            {
                return Err(ApiError::new("RATE_LIMITED", 429));
            }
            AuthRepository::insert_rate_bucket(&mut tx, bucket, now)
                .await
                .map_err(unavailable)?;
        }
        tx.commit().await.map_err(unavailable)
    }

    pub async fn maintain(&self) -> Result<MaintenanceResult> {
        let mut cursor = self.maintenance_after.lock().await;
        let mut tx = self.begin().await?;
        let now = now()?;
        let cutoff = now - self.config.auth_retention_seconds as f64;
        let batch = i64::try_from(self.config.auth_maintenance_batch).map_err(unavailable)?;
        let maintenance = AuthRepository::maintain(
            &mut tx,
            cutoff,
            now,
            now - LEGACY_BUCKET_SECONDS,
            cursor.as_ref(),
            batch,
        )
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        let candidates = maintenance.candidates;
        *cursor = if candidates.len() == self.config.auth_maintenance_batch {
            candidates
                .into_iter()
                .last()
                .map(|(id, expiry)| (expiry, id))
        } else {
            None
        };
        Ok(MaintenanceResult {
            sessions_removed: maintenance.sessions_removed,
            rate_buckets_removed: maintenance.rate_buckets_removed,
        })
    }
}
