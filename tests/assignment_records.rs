use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use cirnet_contracts_native::validation::Registry;
use cirnet_remote_native::assignments::AssignmentService;
use cirnet_remote_native::auth::{self, AuthService, SessionContext};
use cirnet_remote_native::config::Config;
use cirnet_remote_native::db::{WriteDb, migrations::migrate};
use serde_json::{Value, json};
use sqlx::postgres::PgPoolOptions;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::types::Json;

const MAX: i64 = 9_007_199_254_740_991;

fn sqlite_url(path: &Path) -> String {
    format!("sqlite:///{}", path.to_string_lossy().replace('\\', "/"))
}

fn definition(id: &str, title: &str) -> Value {
    // Exported from a native project with an exact flexible package and two board contacts.
    json!({"schema_version": "3.0", "assignment_id": id, "title": title,
        "lab_endpoints": [{"endpoint_id": "UNRESOLVED", "role": "INPUT_SOURCE"}],
        "assessment_policy": "FUNCTIONAL_ONLY",
        "reference_design_graph": serde_json::from_str::<Value>(
            include_str!("fixtures/assignments/assignment-reference-v1.3.json")).unwrap(),
        "expected_behavior": {"truth_table": [{"inputs": {"A": 0}, "outputs": {"Y": 1}}]}})
}

async fn guest(auth: &AuthService) -> SessionContext {
    auth.ensure_session(None, false, true)
        .await
        .unwrap()
        .context
        .unwrap()
}

async fn login(auth: &AuthService, username: &str, password: &str) -> SessionContext {
    auth.login(&guest(auth).await, username, password, "assignment-fixture")
        .await
        .unwrap()
        .context
}

async fn actors(db: &WriteDb, config: &Config, fixture: Option<&Path>) -> [SessionContext; 6] {
    if let Some(fixture) = fixture {
        let ids: Value = serde_json::from_slice(&std::fs::read(fixture).unwrap()).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        let mut contexts = Vec::new();
        for name in ["teacher", "teacher2", "student", "other", "admin", "guest"] {
            let id = ids[name].as_str().unwrap();
            let row = db.reads().session_by_id(id).await.unwrap().unwrap();
            contexts.push(auth::context_from_row(row, true, now).unwrap());
        }
        return contexts.try_into().unwrap_or_else(|_| unreachable!());
    }
    let auth = AuthService::new(db.clone(), config.clone()).await.unwrap();
    let password = uuid::Uuid::new_v4().simple().to_string();
    auth.bootstrap_admin("assign-v3-admin", &password, None)
        .await
        .unwrap();
    let admin = login(&auth, "assign-v3-admin", &password).await;
    for (name, role) in [
        ("assign-v3-teacher", "INSTRUCTOR"),
        ("assign-v3-other", "INSTRUCTOR"),
        ("assign-v3-student", "STUDENT"),
    ] {
        auth.create_user(&admin, name, &password, role, None)
            .await
            .unwrap();
    }
    [
        login(&auth, "assign-v3-teacher", &password).await,
        login(&auth, "assign-v3-teacher", &password).await,
        login(&auth, "assign-v3-student", &password).await,
        login(&auth, "assign-v3-other", &password).await,
        admin,
        guest(&auth).await,
    ]
}

macro_rules! raise_revision {
    ($pool:expr, $teacher:expr, $value:expr) => {{
        let mut tx = $pool.begin().await.unwrap();
        sqlx::query("INSERT INTO assignment_revisions (assignment_id, revision, definition, saved_by, saved_at)
            VALUES ('canonical-limit', $1, $2, $3, 1700000000.25)")
            .bind(MAX).bind(Json($value)).bind($teacher)
            .execute(&mut *tx).await.unwrap();
        let updated = sqlx::query("UPDATE assignment_documents SET revision = $1 WHERE assignment_id = 'canonical-limit'")
            .bind(MAX).execute(&mut *tx).await.unwrap().rows_affected();
        assert_eq!(updated, 1);
        tx.commit().await.unwrap();
    }};
}

macro_rules! seed_archived_definition {
    ($pool:expr, $id:expr) => {{
        let mut tx = $pool.begin().await.unwrap();
        let legacy = json!({
            "schema_version": "2.0", "assignment_id": $id, "title": "Archived fixture",
            "lab_endpoints": [], "assessment_policy": "FUNCTIONAL_ONLY",
            "reference_design_graph": {
                "schema_version": "1.2", "circuit_id": "archived",
                "modules": [], "connections": []
            }
        });
        let changed = sqlx::query(
            "UPDATE assignment_revisions SET definition = $1 WHERE assignment_id = $2",
        )
        .bind(Json(&legacy))
        .bind($id)
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
        assert_eq!(changed, 2);
        let changed = sqlx::query("UPDATE lab_assignments SET payload = $1 WHERE assignment_id = $2")
            .bind(Json(&legacy))
            .bind($id)
            .execute(&mut *tx)
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(changed, 1);
        tx.commit().await.unwrap();
    }};
}

macro_rules! check_data {
    ($pool:expr, $admin:expr, $teacher:expr) => {{
        let versions: Vec<i64> = sqlx::query_scalar(
            "SELECT revision FROM assignment_revisions WHERE assignment_id = 'assignment' ORDER BY revision")
            .fetch_all($pool).await.unwrap();
        assert_eq!(versions, [1, 2, 3, 4, 5]);
        let old: String = sqlx::query_scalar(
            "SELECT CAST(definition AS TEXT) FROM assignment_revisions WHERE assignment_id = 'assignment' AND revision = 2")
            .fetch_one($pool).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&old).unwrap(), definition("assignment", "Original"));
        let audit: Vec<String> = sqlx::query_scalar(
            "SELECT action FROM auth_audit WHERE actor_id = $1 AND subject_id = 'assignment' ORDER BY sequence")
            .bind($admin).fetch_all($pool).await.unwrap();
        assert!(audit.contains(&"ASSIGNMENT_ADMIN_READ".to_owned()));
        assert!(audit.contains(&"ASSIGNMENT_ADMIN_PUBLICATION".to_owned()));
        let revoked = sqlx::query(
            "UPDATE auth_sessions SET revoked = TRUE WHERE session_id = $1")
            .bind($teacher).execute($pool).await.unwrap().rows_affected();
        assert_eq!(revoked, 1);
    }};
}

async fn verify(url: &str, fixture: Option<&Path>) {
    let config = Config::from_vars(&HashMap::from([
        ("CIRNET_DATABASE_URL".to_owned(), url.to_owned()),
        ("CIRNET_ALLOW_GUEST".to_owned(), "true".to_owned()),
        ("CIRNET_REMOTE_READ_ONLY".to_owned(), "false".to_owned()),
    ]))
    .unwrap();
    let registry = Arc::new(
        Registry::load(Path::new(&std::env::var("CIRNET_CONTRACTS_ROOT").unwrap())).unwrap(),
    );
    let db = WriteDb::open_existing(url).await.unwrap();
    let service = AssignmentService::new(db.clone(), config.clone(), registry.clone());
    let peer = AssignmentService::new(
        WriteDb::open_existing(url).await.unwrap(),
        config.clone(),
        registry,
    );
    let [teacher, teacher2, student, other, admin, guest] = actors(&db, &config, fixture).await;
    assert_eq!(teacher.owner_id, teacher2.owner_id);
    assert_ne!(teacher.session_id, teacher2.session_id);

    let original = definition("assignment", "Original");
    let created = service.create(&teacher, &original).await.unwrap();
    assert_eq!(created["revision"], 1);
    assert!(created["published_revision"].is_null());
    assert_eq!(created["definition"], original);
    assert_eq!(
        service.create(&teacher, &original).await.unwrap_err().code,
        "ASSIGNMENT_EXISTS"
    );
    for actor in [&student, &other] {
        assert_eq!(
            service
                .get_document(actor, "assignment")
                .await
                .unwrap_err()
                .code,
            "FORBIDDEN"
        );
        assert_eq!(
            service
                .get_disclosed(actor, "assignment")
                .await
                .unwrap_err()
                .code,
            "FORBIDDEN"
        );
    }
    assert_eq!(
        service.get_document(&admin, "assignment").await.unwrap()["owner_id"],
        teacher.owner_id.as_deref().unwrap()
    );
    let invalid = service
        .save(
            &teacher,
            "assignment",
            &json!({"base_revision": 1,
        "definition": definition("different", "Wrong ID")}),
        )
        .await
        .unwrap_err();
    assert_eq!(invalid.code, "ASSIGNMENT_ID_MISMATCH");

    for invalid in [
        json!(1.5),
        json!(true),
        json!(0.0),
        json!(9_007_199_254_740_992.0),
        serde_json::from_str::<Value>("9007199254740991000000").unwrap(),
    ] {
        assert_eq!(
            service
                .publish(
                    &teacher,
                    "assignment",
                    &json!({"base_revision": invalid, "published": true})
                )
                .await
                .unwrap_err()
                .status,
            422
        );
    }
    let published = service
        .publish(
            &teacher,
            "assignment",
            &json!({"base_revision": 1.0, "published": true}),
        )
        .await
        .unwrap();
    assert_eq!(published["published_revision"], 2);
    let public = service.get_disclosed(&student, "assignment").await.unwrap();
    assert_eq!(
        public,
        json!({"schema_version": "3.0", "assignment_id": "assignment", "title": "Original",
        "lab_endpoints": [{"endpoint_id": "UNRESOLVED", "role": "INPUT_SOURCE"}],
        "assessment_policy": "FUNCTIONAL_ONLY", "document_kind": "student", "published": true,
        "feedback_policy": "observed_only"})
    );
    assert_eq!(
        service.get_disclosed(&guest, "assignment").await.unwrap(),
        public
    );
    let selected = service
        .resolve_snapshot(student.owner_id.as_deref().unwrap(), "assignment")
        .await
        .unwrap();
    assert_eq!(selected.revision, 2);
    assert_eq!(selected.definition, original);

    // Independent pools and distinct author sessions contend on one document.
    let first =
        json!({"base_revision": 2.0, "definition": definition("assignment", "First draft")});
    let second =
        json!({"base_revision": 2, "definition": definition("assignment", "Second draft")});
    let (a, b) = tokio::join!(
        service.save(&teacher, "assignment", &first),
        peer.save(&teacher2, "assignment", &second)
    );
    let (saved, conflict) = match (a, b) {
        (Ok(saved), Err(conflict)) | (Err(conflict), Ok(saved)) => (saved, conflict),
        _ => panic!("expected exactly one winning assignment revision"),
    };
    assert_eq!(conflict.code, "REVISION_CONFLICT");
    assert_eq!(conflict.current_revision, Some(3));
    assert_eq!(saved["revision"], 3);
    assert_eq!(saved["published_revision"], 2);
    assert_eq!(
        service.get_disclosed(&student, "assignment").await.unwrap(),
        public
    );

    let mut tx = db.begin().await.unwrap();
    let current = auth::authorize_session(
        &mut tx,
        &student.session_id,
        student.owner_id.as_deref().unwrap(),
        &config,
    )
    .await
    .unwrap();
    assert_eq!(
        service
            .authorize_snapshot(
                &mut tx,
                &current,
                "assignment",
                selected.revision,
                &selected.definition
            )
            .await
            .unwrap(),
        json!({"assignment_id": "assignment", "revision": 2})
    );
    tx.commit().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let current = auth::authorize_session(
        &mut tx,
        &student.session_id,
        student.owner_id.as_deref().unwrap(),
        &config,
    )
    .await
    .unwrap();
    assert_eq!(
        service
            .authorize_snapshot(
                &mut tx,
                &current,
                "assignment",
                selected.revision,
                &definition("assignment", "Different")
            )
            .await
            .unwrap_err()
            .code,
        "ASSIGNMENT_CHANGED"
    );
    tx.rollback().await.unwrap();

    let unpublish = service
        .publish(
            &admin,
            "assignment",
            &json!({"base_revision": 3, "published": false}),
        )
        .await
        .unwrap();
    assert!(unpublish["published_revision"].is_null());
    let mut tx = db.begin().await.unwrap();
    let current = auth::authorize_session(
        &mut tx,
        &student.session_id,
        student.owner_id.as_deref().unwrap(),
        &config,
    )
    .await
    .unwrap();
    assert_eq!(
        service
            .authorize_snapshot(
                &mut tx,
                &current,
                "assignment",
                selected.revision,
                &selected.definition
            )
            .await
            .unwrap_err()
            .code,
        "FORBIDDEN"
    );
    tx.rollback().await.unwrap();
    let result = service
        .publish(
            &teacher,
            "assignment",
            &json!({"base_revision": 4, "published": true, "feedback_policy": "detailed"}),
        )
        .await
        .unwrap();
    assert_eq!(result["published_revision"], 5);
    let new_public = service.get_disclosed(&student, "assignment").await.unwrap();
    assert_eq!(new_public["title"], saved["title"]);
    assert_eq!(new_public["feedback_policy"], "detailed");

    let canonical_limit = definition("canonical-limit", "Revision limit");
    service.create(&teacher, &canonical_limit).await.unwrap();
    if let Some(path) = url.strip_prefix("sqlite:///") {
        let pool = SqlitePoolOptions::new()
            .connect_with(SqliteConnectOptions::new().filename(path))
            .await
            .unwrap();
        raise_revision!(&pool, teacher.owner_id.as_deref().unwrap(), canonical_limit);
    } else {
        let pool = PgPoolOptions::new().connect(url).await.unwrap();
        raise_revision!(&pool, teacher.owner_id.as_deref().unwrap(), canonical_limit);
    }
    assert_eq!(
        service
            .publish(
                &teacher,
                "canonical-limit",
                &json!({"base_revision": MAX, "published": true})
            )
            .await
            .unwrap_err()
            .code,
        "REVISION_LIMIT_REACHED"
    );
    assert_eq!(
        service
            .publish(
                &teacher,
                "canonical-limit",
                &json!({"base_revision": MAX as f64, "published": true})
            )
            .await
            .unwrap_err()
            .code,
        "REVISION_LIMIT_REACHED"
    );
    let created = service
        .create(&other, &definition("foreign", "Foreign"))
        .await
        .unwrap();
    assert_eq!(created["owner_id"], other.owner_id.as_deref().unwrap());
    let page = service.list_documents(&teacher, 1, None).await.unwrap();
    let cursor = page["next_cursor"].as_str().unwrap();
    let second_page = service
        .list_documents(&teacher, 1, Some(cursor))
        .await
        .unwrap();
    assert_eq!(second_page["items"].as_array().unwrap().len(), 1);
    assert!(second_page["next_cursor"].is_null());
    assert!(second_page["items"][0].get("definition").is_none());
    assert_eq!(
        service
            .list_documents(&other, 1, Some(cursor))
            .await
            .unwrap_err()
            .code,
        "INVALID_CURSOR"
    );

    let mut invalid = definition("invalid-contact", "Unknown contact");
    invalid["reference_design_graph"]["physical"]["mounts"][0]["contacts"][0]["contact"] =
        json!("missing");
    assert_eq!(
        service.create(&teacher, &invalid).await.unwrap_err().status,
        422
    );
    assert_eq!(
        service
            .get_document(&teacher, "invalid-contact")
            .await
            .unwrap_err()
            .code,
        "ASSIGNMENT_NOT_FOUND"
    );

    for version in ["1.0", "1.1", "1.2"] {
        let mut old = definition("historical-graph", "Historical graph");
        old["reference_design_graph"] = json!({"schema_version": version, "circuit_id": "old",
            "modules": [], "connections": []});
        assert_eq!(
            service.create(&teacher, &old).await.unwrap_err().status,
            422
        );
    }
    let archived_id = "archived-assignment";
    service
        .create(&teacher, &definition(archived_id, "Fixture"))
        .await
        .unwrap();
    service
        .publish(
            &teacher,
            archived_id,
            &json!({"base_revision": 1, "published": true}),
        )
        .await
        .unwrap();
    if let Some(path) = url.strip_prefix("sqlite:///") {
        let pool = SqlitePoolOptions::new()
            .connect_with(SqliteConnectOptions::new().filename(path))
            .await
            .unwrap();
        seed_archived_definition!(&pool, archived_id);
    } else {
        let pool = PgPoolOptions::new().connect(url).await.unwrap();
        seed_archived_definition!(&pool, archived_id);
    }
    assert_eq!(
        service
            .get_disclosed(&student, archived_id)
            .await
            .unwrap_err()
            .code,
        "UNSUPPORTED_DOCUMENT_VERSION"
    );
    assert!(
        service.list_documents(&teacher, 100, None).await.unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["assignment_id"] != archived_id)
    );
    if fixture.is_some() {
        let id = "revision-limit";
        assert_eq!(
            service.get_document(&teacher, id).await.unwrap_err().code,
            "UNSUPPORTED_DOCUMENT_VERSION"
        );
        assert_eq!(
            service
                .publish(
                    &teacher,
                    id,
                    &json!({"base_revision": MAX, "published": true})
                )
                .await
                .unwrap_err()
                .code,
            "UNSUPPORTED_DOCUMENT_VERSION"
        );
    }
    let listed = service.list_disclosed(&student).await.unwrap();
    assert_eq!(listed, json!([new_public]));
    assert!(listed[0].get("reference_design_graph").is_none());
    assert!(listed[0].get("expected_behavior").is_none());

    let admin_id = admin.owner_id.as_deref().unwrap();
    if let Some(path) = url.strip_prefix("sqlite:///") {
        let pool = SqlitePoolOptions::new()
            .connect_with(SqliteConnectOptions::new().filename(path))
            .await
            .unwrap();
        check_data!(&pool, admin_id, &teacher.session_id);
    } else {
        let pool = PgPoolOptions::new()
            .connect(&url.replacen("postgresql+psycopg://", "postgresql://", 1))
            .await
            .unwrap();
        check_data!(&pool, admin_id, &teacher.session_id);
    }
    assert_eq!(
        service
            .save(
                &teacher,
                "assignment",
                &json!({"base_revision": 5, "definition": original})
            )
            .await
            .unwrap_err()
            .code,
        "SESSION_EXPIRED"
    );
}

#[tokio::test]
#[ignore = "requires Contracts and allocator-owned artifact session"]
async fn sqlite_assignment_records() {
    let root = std::env::var_os("CIRNET_ARTIFACTS_SESSION").unwrap();
    let dir = Path::new(&root).join(format!("assignment-v3-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&dir).unwrap();
    let url = sqlite_url(&dir.join("assignment.sqlite"));
    migrate(&url).await.unwrap();
    verify(&url, None).await;
}

#[tokio::test]
#[ignore = "requires an isolated loopback PostgreSQL assignment database"]
async fn postgres_assignment_records() {
    let url = std::env::var("CIRNET_REMOTE_ASSIGNMENT_FIXTURE_POSTGRES")
        .unwrap()
        .replacen("postgresql+psycopg://", "postgresql://", 1);
    let target = url::Url::parse(&url).unwrap();
    assert!(
        target.scheme() == "postgresql"
            && matches!(target.host_str(), Some("127.0.0.1" | "[::1]"))
            && target.path().starts_with("/cirnet_stage4_db_")
            && target.query().is_none(),
        "expected an isolated loopback fixture database"
    );
    let fixture = std::env::var_os("CIRNET_REMOTE_ASSIGNMENT_FIXTURE_DIR")
        .map(|dir| Path::new(&dir).join("postgres-actors.json"));
    if fixture.is_none() {
        migrate(&url).await.unwrap();
    }
    verify(&url, fixture.as_deref()).await;
}
