use super::*;
use cirnet_contracts_native::capture::encode_digital;

fn fixture(name: &str, max_bytes: usize, max_files: usize) -> (CaptureStore, Registry, PathBuf) {
    let owned = PathBuf::from(std::env::var_os("CIRNET_ARTIFACTS_SESSION").unwrap())
        .canonicalize()
        .unwrap();
    let root = PathBuf::from(std::env::var_os("CIRNET_REMOTE_CAPTURE_TEST_DIR").unwrap())
        .canonicalize()
        .unwrap();
    assert!(root.starts_with(owned));
    let directory = root.join(format!("{name}-{}", Uuid::new_v4().simple()));
    let registry = Registry::load(Path::new(
        &std::env::var_os("CIRNET_CONTRACTS_ROOT").unwrap(),
    ))
    .unwrap();
    (
        CaptureStore::with_limits(&directory, max_bytes, max_files).unwrap(),
        registry,
        directory,
    )
}

fn binary() -> Vec<u8> {
    encode_digital(
        &json!([
            {"signal":"Y","time_ns":0,"value":"X"},
            {"signal":"A","time_ns":1,"value":0},
            {"signal":"Y","time_ns":2,"value":1},
        ]),
        &json!(3),
    )
    .unwrap()
}

#[tokio::test]
#[ignore = "requires a canonical owned capture-test directory and pinned Contracts"]
async fn restores_the_catalog_and_matching_ncap_with_post_cutover_writes() {
    use cirnet_database::{Pool, WritePool, admin};
    use sqlx::types::Json;

    let (store, registry, directory) = fixture("recovery", DEFAULT_BYTES, DEFAULT_FILES);
    // The fixture validated the canonical owner. Use its original path spelling
    // in SQLite URLs, where the Windows verbatim prefix would contain a '?'.
    let directory = PathBuf::from(std::env::var_os("CIRNET_REMOTE_CAPTURE_TEST_DIR").unwrap())
        .join(directory.file_name().unwrap());
    let payload = binary();
    let result = json!({"available":true,"duration_ns":3,"sample_count":3});
    let metadata = store
        .seal(&registry, "simulation", &result, &payload)
        .unwrap();
    let id = metadata["capture_id"].as_str().unwrap();
    let url = |path: &Path| format!("sqlite:///{}", path.to_string_lossy().replace('\\', "/"));
    let live = url(&directory.join("remote.sqlite"));
    crate::db::migrations::migrate(&live).await.unwrap();
    let db = WritePool::open_existing(&live).await.unwrap();
    let Pool::Sqlite(pool) = db.reads() else {
        panic!("expected SQLite");
    };
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO lab_experiments (experiment_id, owner_id, payload) VALUES ('fixture', 'owner', '{}')")
        .execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO lab_captures VALUES ($1, 'fixture', $2, 1, TRUE, FALSE)")
        .bind(id)
        .bind(Json(&metadata))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let previous = directory.join("previous.sqlite");
    admin::backup_sqlite(&live, &previous).await.unwrap();

    // A post-cutover write must be accounted for before choosing a recovery set.
    let updated =
        sqlx::query("UPDATE lab_experiments SET payload = $1 WHERE experiment_id = 'fixture'")
            .bind(Json(json!({"revision": 2})))
            .execute(&pool)
            .await
            .unwrap();
    assert_eq!(updated.rows_affected(), 1);
    let current = directory.join("current.sqlite");
    let restored = directory.join("restored.sqlite");
    admin::backup_sqlite(&live, &current).await.unwrap();
    admin::restore_sqlite(&current, &restored).await.unwrap();
    let recovered_dir = directory.join("restored-captures");
    std::fs::create_dir(&recovered_dir).unwrap();
    let recovered = CaptureStore::new(&recovered_dir).unwrap();
    let file = format!("{id}.ncap");
    std::fs::copy(directory.join(&file), recovered_dir.join(&file)).unwrap();

    let backup_pool = Pool::open_readonly(&url(&previous)).await.unwrap();
    let restored_pool = Pool::open_readonly(&url(&restored)).await.unwrap();
    let (Pool::Sqlite(backup_pool), Pool::Sqlite(restored_pool)) = (backup_pool, restored_pool)
    else {
        panic!("expected SQLite");
    };
    let earlier: Json<Value> = sqlx::query_scalar("SELECT payload FROM lab_experiments")
        .fetch_one(&backup_pool)
        .await
        .unwrap();
    let current: Json<Value> = sqlx::query_scalar("SELECT payload FROM lab_experiments")
        .fetch_one(&restored_pool)
        .await
        .unwrap();
    assert_eq!(earlier.0, json!({}));
    assert_eq!(current.0, json!({"revision": 2}));
    let restored_metadata: Json<Value> =
        sqlx::query_scalar("SELECT metadata FROM lab_captures WHERE capture_id = $1")
            .bind(id)
            .fetch_one(&restored_pool)
            .await
            .unwrap();
    assert_eq!(restored_metadata.0, metadata);
    assert_eq!(recovered.read(&restored_metadata.0).unwrap(), payload);
    let mut corrupt = payload;
    *corrupt.last_mut().unwrap() ^= 1;
    std::fs::write(recovered_dir.join(file), corrupt).unwrap();
    assert_eq!(
        recovered.read(&restored_metadata.0).unwrap_err().code,
        "CAPTURE_CORRUPT"
    );
    backup_pool.close().await;
    restored_pool.close().await;
    db.close().await;
}

#[test]
#[ignore = "requires a canonical owned capture-test directory and pinned Contracts"]
fn persists_exact_worker_ncap_and_rejects_tampered_payload() {
    let (store, registry, directory) = fixture("exact", DEFAULT_BYTES, DEFAULT_FILES);
    let payload = binary();
    let result = json!({"available":true,"duration_ns":3,"sample_count":3});
    let metadata = store
        .seal(&registry, "simulation", &result, &payload)
        .unwrap();
    let id = metadata["capture_id"].as_str().unwrap();
    assert_eq!(
        metadata["payload_ref"],
        format!("/api/captures/{id}/payload")
    );
    assert_eq!(metadata["signals"], json!(["A", "Y"]));
    assert_eq!(metadata["channel_count"], 2);
    assert_eq!(metadata["payload_byte_count"], payload.len());
    assert_eq!(
        metadata["sha256"],
        format!("{:x}", Sha256::digest(&payload))
    );
    let path = directory.join(format!("{id}.ncap"));
    assert_eq!(std::fs::read(&path).unwrap(), payload);
    assert_eq!(store.read(&metadata).unwrap(), payload);
    store.put(id, &payload).unwrap();
    let mut corrupt = payload.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    assert_eq!(
        store.put(id, &corrupt).unwrap_err().code,
        "CAPTURE_KEY_CONFLICT"
    );
    std::fs::write(&path, &corrupt).unwrap();
    assert_eq!(store.read(&metadata).unwrap_err().code, "CAPTURE_CORRUPT");
    assert!(store.remove(id).unwrap());
    assert!(!store.remove(id).unwrap());
    assert_eq!(
        store.read(&metadata).unwrap_err().code,
        "CAPTURE_UNAVAILABLE"
    );
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
}

#[test]
#[ignore = "requires a canonical owned capture-test directory and pinned Contracts"]
fn enforces_quota_identity_and_unavailable_capture_without_writes() {
    let payload = binary();
    let (store, registry, directory) = fixture("quota", payload.len(), 1);
    let result = json!({"available":false,"code":"NOT_IMPLEMENTED"});
    let metadata = store.seal(&registry, "simulation", &result, &[]).unwrap();
    assert_eq!(metadata["available"], false);
    assert_eq!(metadata["payload_byte_count"], 0);
    assert_eq!(metadata["payload_ref"], Value::Null);
    assert!(!directory.exists());
    assert_eq!(
        store.read(&metadata).unwrap_err().code,
        "CAPTURE_UNAVAILABLE"
    );
    assert_eq!(
        store.put("../outside", &payload).unwrap_err().code,
        "INVALID_CAPTURE_KEY"
    );
    assert_eq!(
        store
            .seal(
                &registry,
                "simulation",
                &json!({"available":true,"duration_ns":3,"sample_count":2}),
                &payload
            )
            .unwrap_err()
            .code,
        "INVALID_CAPTURE"
    );
    let first = "a".repeat(32);
    let second = "b".repeat(32);
    store.put(&first, &payload).unwrap();
    assert_eq!(
        store.put(&second, &payload).unwrap_err().code,
        "CAPTURE_QUOTA_EXCEEDED"
    );
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
}
