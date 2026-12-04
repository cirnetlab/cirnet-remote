//! Versioned assignment authoring, disclosure and admission fences.
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use cirnet_contracts_native::validation::{Registry, ValidationError};
use serde_json::{Map, Value, json};

use crate::auth::{self, SessionContext};
use crate::config::Config;
use crate::db::assignments::{self as store, Head, InsertError};
use crate::db::auth::AuthRepository;
use crate::db::{WriteDb, WriteTx};
use crate::error::ApiError;

const MAX_REVISION: i64 = 9_007_199_254_740_991;
const MAX_DEFINITION_BYTES: usize = 2_000_000;
const DEFINITION_VERSION: &str = "3.0";
const GRAPH_VERSION: &str = "1.3";

#[derive(Clone)]
pub struct AssignmentService {
    db: WriteDb,
    config: Config,
    registry: Arc<Registry>,
}

#[derive(Debug)]
pub struct AssignmentSnapshot {
    pub definition: Value,
    pub revision: i64,
}

#[derive(Clone, Copy)]
struct Actor<'a> {
    principal: &'a str,
    authenticated: bool,
    role: &'a str,
}

impl<'a> Actor<'a> {
    fn from_context(context: &'a SessionContext) -> Result<Self, ApiError> {
        Ok(Self {
            principal: context.principal_id.as_deref().ok_or_else(forbidden)?,
            authenticated: context.authenticated,
            role: &context.role,
        })
    }

    fn is_author(self, head: &Head) -> bool {
        self.authenticated
            && (self.role == "ADMIN"
                || (self.role == "INSTRUCTOR" && self.principal == head.owner_id))
    }

    fn selected_revision(self, head: &Head) -> Option<i64> {
        if self.is_author(head) {
            Some(head.revision)
        } else if head.published {
            head.published_revision
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
enum Change {
    Save,
    Publish,
}

impl Change {
    fn publication(self) -> bool {
        !matches!(self, Self::Save)
    }

    fn contract(self) -> &'static str {
        match self {
            Self::Save => "AssignmentAuthoringSaveV3",
            Self::Publish => "AssignmentAuthoringPublicationV3",
        }
    }
}

impl AssignmentService {
    pub fn new(db: WriteDb, config: Config, registry: Arc<Registry>) -> Self {
        Self {
            db,
            config,
            registry,
        }
    }

    pub async fn create(
        &self,
        context: &SessionContext,
        definition: &Value,
    ) -> Result<Value, ApiError> {
        let value = self.request(
            "AssignmentAuthoringCreateV3",
            &json!({"definition": definition}),
        )?;
        let definition = &value["definition"];
        let id = required_text(definition, "assignment_id")?;
        let time = now()?;
        let (mut tx, current) = self.begin_actor(context, true).await?;
        let actor = Actor::from_context(&current)?;
        store::insert(&mut tx, id, definition, actor.principal, time)
            .await
            .map_err(|error| match error {
                InsertError::Exists => ApiError::new("ASSIGNMENT_EXISTS", 409),
                InsertError::Database(error) => internal(error),
            })?;
        audit(&mut tx, actor.principal, "ASSIGNMENT_CREATED", id).await?;
        let row = head(&mut tx, id, false).await?;
        let result = document(&mut tx, &row).await?;
        finish(tx, result).await
    }

    pub async fn get_document(
        &self,
        context: &SessionContext,
        id: &str,
    ) -> Result<Value, ApiError> {
        let (mut tx, current) = self.begin_actor(context, true).await?;
        let actor = Actor::from_context(&current)?;
        let row = head(&mut tx, id, false).await?;
        if !actor.is_author(&row) {
            return Err(forbidden());
        }
        admin_audit(&mut tx, actor, &row, "ASSIGNMENT_ADMIN_READ").await?;
        let result = document(&mut tx, &row).await?;
        finish(tx, result).await
    }

    pub async fn list_documents(
        &self,
        context: &SessionContext,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<Value, ApiError> {
        if !(1..=100).contains(&limit) {
            return Err(ApiError::new("INVALID_PAGE_LIMIT", 422));
        }
        let (mut tx, current) = self.begin_actor(context, true).await?;
        let actor = Actor::from_context(&current)?;
        let after = decode_cursor(cursor, actor.principal)?;
        let rows = store::list_authoring_heads(
            &mut tx,
            actor.principal,
            actor.role == "ADMIN",
            DEFINITION_VERSION,
            after,
            (limit + 1) as i64,
        )
        .await
        .map_err(internal)?;
        let cursor = (rows.len() > limit)
            .then(|| encode_cursor(actor.principal, rows[limit - 1].head.sequence));
        let mut items = Vec::with_capacity(rows.len().min(limit));
        for row in rows.into_iter().take(limit) {
            if !canonical_graph_version(row.graph_version.as_deref()) {
                return Err(unsupported_version());
            }
            let title = row.title.as_deref().ok_or_else(response_mismatch)?;
            admin_audit(&mut tx, actor, &row.head, "ASSIGNMENT_ADMIN_READ").await?;
            items.push(summary(&row.head, title));
        }
        finish(
            tx,
            json!({"schema_version": DEFINITION_VERSION, "items": items, "next_cursor": cursor}),
        )
        .await
    }

    pub async fn save(
        &self,
        context: &SessionContext,
        id: &str,
        payload: &Value,
    ) -> Result<Value, ApiError> {
        self.replace(context, id, payload, Change::Save).await
    }

    pub async fn publish(
        &self,
        context: &SessionContext,
        id: &str,
        payload: &Value,
    ) -> Result<Value, ApiError> {
        self.replace(context, id, payload, Change::Publish).await
    }

    async fn replace(
        &self,
        context: &SessionContext,
        id: &str,
        payload: &Value,
        change: Change,
    ) -> Result<Value, ApiError> {
        let value = self.request(change.contract(), payload)?;
        if !change.publication() && value["definition"]["assignment_id"].as_str() != Some(id) {
            return Err(ApiError::new("ASSIGNMENT_ID_MISMATCH", 422));
        }
        let (mut tx, current) = self.begin_actor(context, true).await?;
        let actor = Actor::from_context(&current)?;
        let old = head(&mut tx, id, true).await?;
        if !actor.is_author(&old) {
            return Err(forbidden());
        }
        let existing = definition(&mut tx, id, old.revision).await?;
        require_canonical_definition(&existing)?;
        let base = crate::numeric::bounded_integer(&value["base_revision"], 1, MAX_REVISION)
            .ok_or_else(|| ApiError::new("INVALID_CONTRACT", 422))?;
        if base != old.revision {
            return Err(revision_conflict(old.revision));
        }
        if old.revision >= MAX_REVISION {
            return Err(ApiError::new("REVISION_LIMIT_REACHED", 422));
        }
        let revision = old.revision + 1;
        let time = now()?;
        let published = value.get("published").and_then(Value::as_bool);
        let definition = if change.publication() {
            &existing
        } else {
            &value["definition"]
        };
        let selection = match published {
            Some(true) => Some(revision),
            Some(false) => None,
            None => old.published_revision,
        };
        if !store::advance_head(&mut tx, id, base, revision, selection, time)
            .await
            .map_err(internal)?
        {
            return Err(revision_conflict(head(&mut tx, id, false).await?.revision));
        }
        store::insert_revision(&mut tx, id, revision, definition, actor.principal, time)
            .await
            .map_err(internal)?;
        let (action, admin_action) = if let Some(published) = published {
            let policy = value
                .get("feedback_policy")
                .and_then(Value::as_str)
                .unwrap_or(&old.feedback_policy);
            store::update_publication(&mut tx, id, policy, published.then_some(definition))
                .await
                .map_err(internal)?;
            ("ASSIGNMENT_PUBLICATION", "ASSIGNMENT_ADMIN_PUBLICATION")
        } else {
            ("ASSIGNMENT_UPDATED", "ASSIGNMENT_ADMIN_UPDATED")
        };
        audit(&mut tx, actor.principal, action, id).await?;
        admin_audit(&mut tx, actor, &old, admin_action).await?;
        let updated = head(&mut tx, id, false).await?;
        let result = document(&mut tx, &updated).await?;
        finish(tx, result).await
    }

    pub async fn get_disclosed(
        &self,
        context: &SessionContext,
        id: &str,
    ) -> Result<Value, ApiError> {
        let (mut tx, current) = self.begin_actor(context, false).await?;
        let actor = Actor::from_context(&current)?;
        let row = head(&mut tx, id, false).await?;
        let revision = actor.selected_revision(&row).ok_or_else(forbidden)?;
        let value = definition(&mut tx, id, revision).await?;
        require_canonical_definition(&value)?;
        let result = assignment_view(&mut tx, actor, &row, value).await?;
        finish(tx, result).await
    }

    pub async fn list_disclosed(&self, context: &SessionContext) -> Result<Value, ApiError> {
        let (mut tx, current) = self.begin_actor(context, false).await?;
        let actor = Actor::from_context(&current)?;
        let rows = store::list_heads(&mut tx).await.map_err(internal)?;
        let mut result = Vec::new();
        for row in &rows {
            if let Some(revision) = actor.selected_revision(row) {
                let value = definition(&mut tx, &row.assignment_id, revision).await?;
                if value["schema_version"] != DEFINITION_VERSION {
                    continue;
                }
                require_canonical_definition(&value)?;
                result.push(assignment_view(&mut tx, actor, row, value).await?);
            }
        }
        finish(tx, Value::Array(result)).await
    }

    pub async fn resolve_snapshot(
        &self,
        owner: &str,
        id: &str,
    ) -> Result<AssignmentSnapshot, ApiError> {
        let mut tx = self.db.begin().await.map_err(internal)?;
        let user = AuthRepository::user_access(&mut tx, owner)
            .await
            .map_err(internal)?;
        let (role, authenticated) = match &user {
            Some(user) if user.active => (user.role.as_str(), true),
            Some(_) => return Err(forbidden()),
            None => ("STUDENT", false),
        };
        let actor = Actor {
            principal: owner,
            authenticated,
            role,
        };
        let row = head(&mut tx, id, false).await?;
        let revision = actor.selected_revision(&row).ok_or_else(forbidden)?;
        let definition = definition(&mut tx, id, revision).await?;
        tx.commit().await.map_err(internal)?;
        Ok(AssignmentSnapshot {
            definition,
            revision,
        })
    }

    /// Call with the live actor returned by authorize_session on this same
    /// transaction, before inserting the experiment or its operation.
    pub async fn authorize_snapshot(
        &self,
        tx: &mut WriteTx,
        current: &SessionContext,
        id: &str,
        expected: i64,
        expected_definition: &Value,
    ) -> Result<Value, ApiError> {
        let actor = Actor::from_context(current)?;
        let row = head(tx, id, true).await?;
        let selected = actor.selected_revision(&row).ok_or_else(forbidden)?;
        if selected != expected || definition(tx, id, selected).await? != *expected_definition {
            return Err(ApiError::new("ASSIGNMENT_CHANGED", 409));
        }
        admin_audit(tx, actor, &row, "ASSIGNMENT_ADMIN_EXECUTION").await?;
        Ok(json!({"assignment_id": id, "revision": selected}))
    }

    fn request(&self, contract: &str, payload: &Value) -> Result<Value, ApiError> {
        let value = self
            .registry
            .validate(contract, "structural", payload)
            .map_err(contract_error)?;
        if let Some(definition) = value.get("definition") {
            let title = required_text(definition, "title")?;
            if title
                .chars()
                .all(|c| c.is_whitespace() || matches!(c, '\u{001c}'..='\u{001f}'))
            {
                return Err(ApiError::new("INVALID_TITLE", 422));
            }
            let bytes = serde_json::to_vec(definition)
                .map_err(|_| ApiError::new("INVALID_ASSIGNMENT_JSON", 422))?;
            if bytes.len() > MAX_DEFINITION_BYTES {
                return Err(ApiError::new("DOCUMENT_TOO_LARGE", 422));
            }
        }
        Ok(value)
    }

    async fn begin_actor(
        &self,
        context: &SessionContext,
        author: bool,
    ) -> Result<(WriteTx, SessionContext), ApiError> {
        let owner = context
            .owner_id
            .as_deref()
            .ok_or_else(|| ApiError::new("SESSION_EXPIRED", 401))?;
        let mut tx = self.db.begin().await.map_err(internal)?;
        let current =
            auth::authorize_session(&mut tx, &context.session_id, owner, &self.config).await?;
        if author
            && (!current.authenticated || !matches!(current.role.as_str(), "INSTRUCTOR" | "ADMIN"))
        {
            return Err(forbidden());
        }
        Ok((tx, current))
    }
}

async fn head(tx: &mut WriteTx, id: &str, lock: bool) -> Result<Head, ApiError> {
    store::head(tx, id, lock)
        .await
        .map_err(internal)?
        .ok_or_else(|| ApiError::new("ASSIGNMENT_NOT_FOUND", 404))
}

async fn definition(tx: &mut WriteTx, id: &str, revision: i64) -> Result<Value, ApiError> {
    store::definition(tx, id, revision)
        .await
        .map_err(internal)?
        .ok_or_else(|| ApiError::new("ASSIGNMENT_REVISION_NOT_FOUND", 404))
}

async fn audit(tx: &mut WriteTx, actor: &str, action: &str, id: &str) -> Result<(), ApiError> {
    AuthRepository::audit(tx, now()?, Some(actor), action, id)
        .await
        .map_err(internal)
}

async fn admin_audit(
    tx: &mut WriteTx,
    actor: Actor<'_>,
    head: &Head,
    action: &str,
) -> Result<(), ApiError> {
    if actor.role == "ADMIN" && actor.principal != head.owner_id {
        audit(tx, actor.principal, action, &head.assignment_id).await?;
    }
    Ok(())
}

fn summary(head: &Head, title: &str) -> Value {
    json!({
        "schema_version": DEFINITION_VERSION,
        "assignment_id": head.assignment_id, "owner_id": head.owner_id,
        "revision": head.revision, "published_revision": head.published_revision,
        "published": head.published, "feedback_policy": head.feedback_policy,
        "created_at": head.created_at, "updated_at": head.updated_at, "title": title,
    })
}

async fn document(tx: &mut WriteTx, head: &Head) -> Result<Value, ApiError> {
    let definition = definition(tx, &head.assignment_id, head.revision).await?;
    require_canonical_definition(&definition)?;
    let mut result = summary(head, required_text(&definition, "title")?);
    result["definition"] = definition;
    Ok(result)
}

async fn assignment_view(
    tx: &mut WriteTx,
    actor: Actor<'_>,
    head: &Head,
    value: Value,
) -> Result<Value, ApiError> {
    admin_audit(tx, actor, head, "ASSIGNMENT_ADMIN_READ").await?;
    if actor.is_author(head) {
        let Value::Object(mut full) = value else {
            return Err(response_mismatch());
        };
        full.insert("document_kind".into(), json!("instructor"));
        full.insert("owner_id".into(), json!(head.owner_id));
        full.insert("published".into(), json!(head.published));
        full.insert("feedback_policy".into(), json!(head.feedback_policy));
        return Ok(Value::Object(full));
    }
    let mut public = Map::new();
    for name in [
        "schema_version",
        "assignment_id",
        "title",
        "assessment_policy",
    ] {
        public.insert(
            name.into(),
            value.get(name).cloned().ok_or_else(response_mismatch)?,
        );
    }
    let endpoints = value
        .get("lab_endpoints")
        .and_then(Value::as_array)
        .ok_or_else(response_mismatch)?;
    let endpoints = endpoints
        .iter()
        .map(|endpoint| {
            Value::Object(
                ["endpoint_id", "role", "channel", "required"]
                    .into_iter()
                    .filter_map(|name| {
                        endpoint
                            .get(name)
                            .map(|value| (name.to_owned(), value.clone()))
                    })
                    .collect(),
            )
        })
        .collect();
    public.insert("lab_endpoints".into(), Value::Array(endpoints));
    public.insert("document_kind".into(), json!("student"));
    public.insert("published".into(), json!(true));
    public.insert("feedback_policy".into(), json!(head.feedback_policy));
    Ok(Value::Object(public))
}

fn decode_cursor(cursor: Option<&str>, principal: &str) -> Result<i64, ApiError> {
    let Some(cursor) = cursor else { return Ok(0) };
    let invalid = || ApiError::new("INVALID_CURSOR", 422);
    if cursor.len() > 256 {
        return Err(invalid());
    }
    let mut encoded = cursor.replace('-', "+").replace('_', "/");
    let pad = (4 - encoded.len() % 4) % 4;
    encoded.extend(std::iter::repeat_n('=', pad));
    let bytes = STANDARD.decode(encoded).map_err(|_| invalid())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let object = value.as_object().ok_or_else(invalid)?;
    if object.len() != 3
        || object.get("version").and_then(Value::as_i64) != Some(1)
        || object.get("scope").and_then(Value::as_str) != Some(principal)
    {
        return Err(invalid());
    }
    object
        .get("after")
        .and_then(Value::as_i64)
        .filter(|after| (0..=MAX_REVISION).contains(after))
        .ok_or_else(invalid)
}

fn encode_cursor(principal: &str, after: i64) -> String {
    URL_SAFE_NO_PAD.encode(json!({"version": 1, "scope": principal, "after": after}).to_string())
}

fn required_text<'a>(value: &'a Value, name: &str) -> Result<&'a str, ApiError> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(response_mismatch)
}

fn canonical_graph_version(version: Option<&str>) -> bool {
    version.is_none_or(|version| version == GRAPH_VERSION)
}

fn require_canonical_definition(definition: &Value) -> Result<(), ApiError> {
    if definition["schema_version"] != DEFINITION_VERSION
        || !canonical_graph_version(
            definition
                .pointer("/reference_design_graph/schema_version")
                .and_then(Value::as_str),
        )
    {
        return Err(unsupported_version());
    }
    Ok(())
}

fn unsupported_version() -> ApiError {
    ApiError::new("UNSUPPORTED_DOCUMENT_VERSION", 422)
}

fn revision_conflict(revision: i64) -> ApiError {
    ApiError::new("REVISION_CONFLICT", 409).with_revision(revision)
}

fn forbidden() -> ApiError {
    ApiError::new("FORBIDDEN", 403)
}

fn response_mismatch() -> ApiError {
    ApiError::new("RESPONSE_CONTRACT_MISMATCH", 500)
}

fn internal(_: impl std::fmt::Display) -> ApiError {
    ApiError::new("INTERNAL_ERROR", 500)
}

fn now() -> Result<f64, ApiError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs_f64())
        .map_err(internal)
}

fn contract_error(error: ValidationError) -> ApiError {
    match error {
        ValidationError::Invalid(mut issue) => {
            issue.message = "The field does not match its declared contract.".into();
            let issue = serde_json::to_value(issue).expect("serializable validation issue");
            ApiError::new("INVALID_CONTRACT", 422).with_issues(vec![issue])
        }
        error => internal(error),
    }
}

async fn finish(tx: WriteTx, result: Value) -> Result<Value, ApiError> {
    tx.commit().await.map_err(internal)?;
    Ok(result)
}

impl AssignmentService {
    pub async fn may_disclose_experiment_feedback(
        &self,
        owner: &str,
        assignment: &str,
    ) -> Result<bool, ApiError> {
        self.db
            .reads()
            .assignment_feedback_allowed(owner, assignment)
            .await
            .map_err(internal)
    }
}
