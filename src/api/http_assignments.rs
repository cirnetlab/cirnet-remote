//! Assignment HTTP contracts; every read retains the service's authority fence.
use crate::{
    auth::SessionContext,
    error::ApiError,
    http_api::AppState,
    http_projects::{contract_body_profile, decode_path},
};
use axum::response::{IntoResponse, Response};
use http::{Method, StatusCode};

fn error(mut error: ApiError) -> ApiError {
    if matches!(
        error.code.as_str(),
        "ASSIGNMENT_NOT_FOUND" | "ASSIGNMENT_REVISION_NOT_FOUND"
    ) {
        error.code = "NOT_FOUND".into();
        error.message = error.code.clone();
    }
    error
}
pub async fn dispatch(
    method: &Method,
    uri: &http::Uri,
    state: &AppState,
    context: &SessionContext,
    body: &[u8],
) -> Option<Result<Response, ApiError>> {
    let decoded = decode_path(uri.path());
    let route = decoded.strip_prefix("/api/v3/")?;
    let parts: Vec<_> = route.split('/').collect();
    let operation = match parts.as_slice() {
        ["assignments"] if *method == Method::GET => "list_disclosed",
        ["assignments", _] if *method == Method::GET => "get_disclosed",
        ["assignment-documents"] if *method == Method::GET => "list",
        ["assignment-documents"] if *method == Method::POST => "create",
        ["assignment-documents", _] if *method == Method::GET => "get",
        ["assignment-documents", _] if *method == Method::PUT => "save",
        ["assignment-documents", _, "publication"] if *method == Method::PATCH => "publish",
        _ => return None,
    };
    Some(
        async {
            let service = state
                .assignments
                .as_ref()
                .ok_or_else(|| ApiError::new("UNAVAILABLE", 503))?;
            let result = match operation {
                "list_disclosed" => service.list_disclosed(context).await,
                "get_disclosed" => service.get_disclosed(context, parts[1]).await,
                "list" => {
                    let (limit, cursor) = crate::http_api::page_query(uri.query())?;
                    service
                        .list_documents(context, limit as usize, cursor.as_deref())
                        .await
                }
                "get" => service.get_document(context, parts[1]).await,
                "create" | "save" | "publish" => {
                    let name = match operation {
                        "create" => "AssignmentAuthoringCreateV3",
                        "save" => "AssignmentAuthoringSaveV3",
                        _ => "AssignmentAuthoringPublicationV3",
                    };
                    let value = contract_body_profile(&state.registry, name, "structural", body)?;
                    match operation {
                        "create" => service.create(context, &value["definition"]).await,
                        "save" => service.save(context, parts[1], &value).await,
                        _ => service.publish(context, parts[1], &value).await,
                    }
                }
                _ => unreachable!(),
            }
            .map_err(error)?;
            Ok((
                if operation == "create" {
                    StatusCode::CREATED
                } else {
                    StatusCode::OK
                },
                axum::Json(result),
            )
                .into_response())
        }
        .await,
    )
}
