use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use crate::db::Database;
use async_graphql::{
    BatchRequest, BatchResponse, ObjectType, Request, Schema, SubscriptionType, UploadValue,
    Variables,
};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{
    DefaultBodyLimit, FromRequest, Multipart, Path, Query, State, WebSocketUpgrade,
};
use axum::http::header::{AUTHORIZATION, CONTENT_DISPOSITION, CONTENT_TYPE, COOKIE, UPGRADE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use uuid::Uuid;

use super::auth::{UserPermission, UserRole, UserType};
use super::context::{GraphQLContext, UploadStore, attach_request_data};
use super::errors::{missing_variable_errors, shape_errors};
use super::schema::AppSchema;
use super::ws;
use crate::config::ServerConfig;
use crate::db;
use crate::source::SourceRegistry;
use crate::track::Trackers;
use crate::user::jwt::{AuthMode, auth_mode};
use crate::user::role::{
    UserPermission as CoreUserPermission, UserRole as CoreUserRole, UserType as CoreUserType,
};

const PLAYGROUND_HTML: &str = include_str!("../../assets/graphql-playground.html");
const SUBSCRIPTION_OVER_HTTP: &str = "Subscriptions are not supported on this transport.";
const EMPTY_DATA: &str = r#"{"data":{}}"#;

#[derive(Clone, Debug)]
pub struct StoredFile {
    pub path: PathBuf,
    pub filename: String,
}

#[derive(Clone, Debug)]
pub struct TemporaryFileStorage {
    folder: PathBuf,
    files: Arc<RwLock<HashMap<String, StoredFile>>>,
}

impl TemporaryFileStorage {
    pub fn new() -> std::io::Result<Self> {
        let folder = std::env::temp_dir().join(format!("Tachidesk-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder)?;
        Ok(Self {
            folder,
            files: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    pub fn save_file(&self, filename: &str, content: &[u8]) -> std::io::Result<String> {
        self.save_file_with_ttl(filename, content, Duration::from_hours(24))
    }

    pub fn save_file_with_ttl(
        &self,
        filename: &str,
        content: &[u8],
        ttl: Duration,
    ) -> std::io::Result<String> {
        let token = generate_token(filename)?;
        let file = self.folder.join(&token);
        if !file.starts_with(&self.folder) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("File {token} is not in temp folder"),
            ));
        }
        std::fs::write(&file, content)?;
        let stored = StoredFile {
            path: file.clone(),
            filename: filename.to_owned(),
        };
        if let Ok(mut guard) = self.files.write() {
            guard.insert(token.clone(), stored);
        }
        let files = Arc::clone(&self.files);
        let cleanup_token = token.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                tokio::time::sleep(ttl).await;
                let _ = std::fs::remove_file(&file);
                if let Ok(mut guard) = files.write() {
                    guard.remove(&cleanup_token);
                }
            });
        }
        Ok(token)
    }

    #[must_use]
    pub fn retrieve_file(&self, token: &str) -> Option<StoredFile> {
        let stored = self.files.read().ok()?.get(token)?.clone();
        stored.path.exists().then_some(stored)
    }

    #[must_use]
    pub fn folder(&self) -> &std::path::Path {
        &self.folder
    }
}

fn generate_token(filename: &str) -> std::io::Result<String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|err| std::io::Error::other(err.to_string()))?;
    let base = URL_SAFE_NO_PAD.encode(bytes);
    let extension = filename.rsplit_once('.').map_or("", |(_, ext)| ext);
    if extension.is_empty() {
        Ok(base)
    } else {
        Ok(format!("{base}.{extension}"))
    }
}

pub struct GraphQLState<Q, M, S> {
    pub schema: Schema<Q, M, S>,
    pub db: Arc<Database>,
    pub config: Arc<ServerConfig>,
    pub jwt_secret: String,
    pub file_storage: TemporaryFileStorage,
    pub sources: Option<Arc<SourceRegistry>>,
    pub trackers: Option<Arc<Trackers>>,
}

impl<Q, M, S> Clone for GraphQLState<Q, M, S> {
    fn clone(&self) -> Self {
        Self {
            schema: self.schema.clone(),
            db: Arc::clone(&self.db),
            config: Arc::clone(&self.config),
            jwt_secret: self.jwt_secret.clone(),
            file_storage: self.file_storage.clone(),
            sources: self.sources.clone(),
            trackers: self.trackers.clone(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphQLGetQuery {
    query: Option<String>,
    variables: Option<String>,
    operation_name: Option<String>,
    token: Option<String>,
}

struct TempFileGuard {
    paths: Vec<PathBuf>,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        for path in &self.paths {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub fn graphql_router(
    schema: AppSchema,
    db: Arc<Database>,
    config: Arc<ServerConfig>,
    jwt_secret: String,
) -> Router {
    let file_storage = TemporaryFileStorage::new().unwrap_or_else(|_| TemporaryFileStorage {
        folder: std::env::temp_dir(),
        files: Arc::new(RwLock::new(HashMap::new())),
    });
    graphql_router_for_schema(schema, db, config, jwt_secret, file_storage, None, None)
}

pub fn graphql_router_for_schema<Q, M, S>(
    schema: Schema<Q, M, S>,
    db: Arc<Database>,
    config: Arc<ServerConfig>,
    jwt_secret: String,
    file_storage: TemporaryFileStorage,
    sources: Option<Arc<SourceRegistry>>,
    trackers: Option<Arc<Trackers>>,
) -> Router
where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    let state = GraphQLState {
        schema,
        db,
        config,
        jwt_secret,
        file_storage,
        sources,
        trackers,
    };
    Router::new()
        .route(
            "/api/graphql",
            get(handle_get_or_ws::<Q, M, S>).post(handle_post::<Q, M, S>),
        )
        .route(
            "/api/graphql/files/backup/{file}",
            get(handle_retrieve_file::<Q, M, S>),
        )
        .layer(DefaultBodyLimit::disable())
        .with_state(state)
}

async fn handle_get_or_ws<Q, M, S>(
    State(state): State<GraphQLState<Q, M, S>>,
    headers: HeaderMap,
    Query(query): Query<GraphQLGetQuery>,
    ws_upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response
where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    if is_websocket_upgrade(&headers)
        && let Ok(upgrade) = ws_upgrade
    {
        return ws::handle_ws_upgrade(upgrade, headers, state).into_response();
    }
    let Some(query_str) = query.query else {
        return (
            StatusCode::OK,
            [(CONTENT_TYPE, "text/html")],
            PLAYGROUND_HTML,
        )
            .into_response();
    };
    let mut request = Request::new(query_str);
    if let Some(op_name) = query.operation_name {
        request = request.operation_name(op_name);
    }
    if let Some(vars_str) = query.variables {
        match serde_json::from_str::<Variables>(&vars_str) {
            Ok(vars) => request = request.variables(vars),
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        }
    }
    let user = resolve_http_user(&state, &headers, query.token.as_deref()).await;
    let request = attach_request_data(
        request,
        GraphQLContext::new(Arc::clone(&state.db), user)
            .with_sources(state.sources.clone())
            .with_trackers(state.trackers.clone()),
    );
    let errors = missing_variable_errors(&request);
    let response = if errors.is_empty() {
        state.schema.execute(request).await
    } else {
        async_graphql::Response::from_errors(errors)
    };
    json_response(&response)
}

async fn handle_post<Q, M, S>(
    State(state): State<GraphQLState<Q, M, S>>,
    headers: HeaderMap,
    Query(query): Query<GraphQLGetQuery>,
    request: axum::extract::Request,
) -> Response
where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    let content_type = header_str(&headers, &CONTENT_TYPE).unwrap_or("");
    let content_type_lower = content_type.to_ascii_lowercase();
    let is_json = content_type_lower.contains("application/json");
    let is_form = content_type_lower.contains("application/x-www-form-urlencoded");
    let is_multipart = content_type_lower.contains("multipart/form-data");
    if !is_json && !is_form && !is_multipart {
        return (
            StatusCode::BAD_REQUEST,
            [(CONTENT_TYPE, "text/plain")],
            "Invalid mime type",
        )
            .into_response();
    }
    if (is_form || is_multipart)
        && auth_mode(&state.config) == AuthMode::BasicAuth
        && !request
            .extensions()
            .get::<crate::server::CsrfCheck>()
            .is_some_and(crate::server::CsrfCheck::matches)
    {
        return (StatusCode::UNAUTHORIZED, "CSRF mismatch").into_response();
    }

    let user = resolve_http_user(&state, &headers, query.token.as_deref()).await;
    let uploads = UploadStore::new();

    let (batch_request, _guard) = if is_multipart {
        match parse_multipart_request(request, &uploads, &state.file_storage).await {
            Ok(parsed) => parsed,
            Err(status) => {
                return (status, [(CONTENT_TYPE, "text/plain")], "bad multipart").into_response();
            }
        }
    } else if is_form {
        match parse_form_request(request).await {
            Ok(parsed) => (parsed, TempFileGuard { paths: Vec::new() }),
            Err(response) => return response,
        }
    } else {
        match parse_json_request(request).await {
            Ok(parsed) => (parsed, TempFileGuard { paths: Vec::new() }),
            Err(response) => return response,
        }
    };

    let batch_request = if is_multipart {
        promote_upload_queries(batch_request)
    } else {
        batch_request
    };
    let batch_request = {
        let gql_ctx = GraphQLContext::with_uploads(Arc::clone(&state.db), user, uploads)
            .with_sources(state.sources.clone())
            .with_trackers(state.trackers.clone());
        attach_batch_context(batch_request, &gql_ctx)
    };
    let errors = match &batch_request {
        BatchRequest::Single(request) => missing_variable_errors(request),
        BatchRequest::Batch(_) => Vec::new(),
    };
    let response = if errors.is_empty() {
        state.schema.execute_batch(batch_request).await
    } else {
        BatchResponse::Single(async_graphql::Response::from_errors(errors))
    };
    if subscription_over_http(&response) {
        return (
            StatusCode::OK,
            [(CONTENT_TYPE, "application/json")],
            EMPTY_DATA,
        )
            .into_response();
    }
    json_response(&response)
}

fn subscription_over_http(response: &BatchResponse) -> bool {
    matches!(response, BatchResponse::Single(single) if single.errors.iter().any(|error| error.message == SUBSCRIPTION_OVER_HTTP))
}

async fn handle_retrieve_file<Q, M, S>(
    State(state): State<GraphQLState<Q, M, S>>,
    Path(file): Path<String>,
) -> Response {
    let Some(stored) = state.file_storage.retrieve_file(&file) else {
        return server_error();
    };
    let Ok(bytes) = std::fs::read(&stored.path) else {
        return server_error();
    };
    let disposition = format!("attachment; filename=\"{}\"", stored.filename);
    (
        StatusCode::OK,
        [
            (CONTENT_TYPE, "application/octet-stream".to_owned()),
            (CONTENT_DISPOSITION, disposition),
        ],
        bytes,
    )
        .into_response()
}

fn attach_batch_context(batch: BatchRequest, gql_ctx: &GraphQLContext) -> BatchRequest {
    match batch {
        BatchRequest::Single(req) => {
            BatchRequest::Single(attach_request_data(req, gql_ctx.clone()))
        }
        BatchRequest::Batch(reqs) => BatchRequest::Batch(
            reqs.into_iter()
                .map(|req| attach_request_data(req, gql_ctx.clone()))
                .collect(),
        ),
    }
}

async fn parse_json_request(request: axum::extract::Request) -> Result<BatchRequest, Response> {
    let bytes = axum::body::to_bytes(request.into_body(), usize::MAX)
        .await
        .map_err(|_| server_error())?;
    serde_json::from_slice::<BatchRequest>(&bytes).map_err(|_| server_error())
}

fn server_error() -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(CONTENT_TYPE, "text/plain")],
        "Server Error",
    )
        .into_response()
}

async fn parse_form_request(request: axum::extract::Request) -> Result<BatchRequest, Response> {
    let bytes = axum::body::to_bytes(request.into_body(), usize::MAX)
        .await
        .map_err(|_| StatusCode::BAD_REQUEST.into_response())?;
    let raw = std::str::from_utf8(&bytes).map_err(|_| StatusCode::BAD_REQUEST.into_response())?;
    let operations = raw
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(key, value)| {
            let decoded_key = decode_form_component(key);
            (decoded_key == "operations").then(|| decode_form_component(value))
        })
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                [(CONTENT_TYPE, "text/plain")],
                "Cannot find 'operations' body",
            )
                .into_response()
        })?;
    serde_json::from_str::<BatchRequest>(&operations)
        .map_err(|_| StatusCode::BAD_REQUEST.into_response())
}

fn decode_form_component(input: &str) -> String {
    let replaced = input.replace('+', " ");
    percent_encoding::percent_decode_str(&replaced)
        .decode_utf8_lossy()
        .into_owned()
}

struct UploadedPart {
    filename: String,
    content_type: Option<String>,
    path: PathBuf,
    data: Bytes,
}

async fn parse_multipart_request(
    request: axum::extract::Request,
    uploads: &UploadStore,
    file_storage: &TemporaryFileStorage,
) -> Result<(BatchRequest, TempFileGuard), StatusCode> {
    let mut multipart = Multipart::from_request(request, &())
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)?;

    let mut operations: Option<String> = None;
    let mut map_raw: Option<String> = None;
    let mut parts: HashMap<String, UploadedPart> = HashMap::new();
    let mut guard = TempFileGuard { paths: Vec::new() };

    while let Ok(Some(field)) = multipart.next_field().await {
        let Some(name) = field.name().map(str::to_owned) else {
            continue;
        };
        if name == "operations" {
            operations = Some(field.text().await.map_err(|_| StatusCode::BAD_REQUEST)?);
        } else if name == "map" {
            map_raw = Some(field.text().await.map_err(|_| StatusCode::BAD_REQUEST)?);
        } else {
            let filename = field
                .file_name()
                .map_or_else(|| name.clone(), str::to_owned);
            let content_type = field.content_type().map(str::to_owned);
            let data: Bytes = field.bytes().await.map_err(|_| StatusCode::BAD_REQUEST)?;
            let temp_path = file_storage
                .folder()
                .join(format!("upload-{}", Uuid::new_v4()));
            std::fs::write(&temp_path, &data).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            guard.paths.push(temp_path.clone());
            parts.insert(
                name,
                UploadedPart {
                    filename,
                    content_type,
                    path: temp_path,
                    data,
                },
            );
        }
    }

    let ops_str = operations.ok_or(StatusCode::BAD_REQUEST)?;
    let mut batch =
        serde_json::from_str::<BatchRequest>(&ops_str).map_err(|_| StatusCode::BAD_REQUEST)?;
    let map: HashMap<String, Vec<String>> = match map_raw {
        Some(raw) => serde_json::from_str(&raw).map_err(|_| StatusCode::BAD_REQUEST)?,
        None => HashMap::new(),
    };

    for (key, var_paths) in map {
        let Some(part) = parts.get(&key) else {
            continue;
        };
        let _ = uploads.insert(key.clone(), part.path.clone());
        for var_path in var_paths {
            let upload_value = UploadValue {
                filename: part.filename.clone(),
                content_type: part.content_type.clone(),
                content: part.data.clone(),
            };
            apply_upload_to_batch(&mut batch, &var_path, upload_value);
        }
    }

    Ok((batch, guard))
}

fn apply_upload_to_batch(batch: &mut BatchRequest, var_path: &str, value: UploadValue) {
    match batch {
        BatchRequest::Single(req) => req.set_upload(var_path, value),
        BatchRequest::Batch(reqs) => {
            if let Some((idx_str, rest)) = var_path.split_once('.')
                && let Ok(idx) = idx_str.parse::<usize>()
                && let Some(req) = reqs.get_mut(idx)
            {
                req.set_upload(rest, value);
            } else if let Some(req) = reqs.first_mut() {
                req.set_upload(var_path, value);
            }
        }
    }
}

pub(crate) async fn resolve_http_user<Q, M, S>(
    state: &GraphQLState<Q, M, S>,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> UserType {
    let mode = crate::user::jwt::auth_mode(&state.config);
    if matches!(
        mode,
        crate::user::jwt::AuthMode::None | crate::user::jwt::AuthMode::BasicAuth
    ) {
        return convert_user_type(CoreUserType::admin(1));
    }
    if mode == crate::user::jwt::AuthMode::SimpleLogin {
        return UserType::Visitor;
    }
    let auth_header = header_str(headers, &AUTHORIZATION);
    let cookie_token = extract_cookie(headers, "suwayomi-server-token");
    let token =
        crate::user::jwt::token_from_request(auth_header, cookie_token.as_deref(), query_token);
    let Some(token) = token.as_deref().filter(|t| !t.trim().is_empty()) else {
        return UserType::Visitor;
    };
    if let Some(cached) =
        crate::user::jwt::verify_jwt_cached(&state.config, &state.jwt_secret, token)
    {
        return convert_user_type(cached);
    }
    let Ok(conn) = db::connect(&state.db).await else {
        return UserType::Visitor;
    };
    let core_user =
        crate::user::jwt::verify_jwt(&conn, &state.config, &state.jwt_secret, token).await;
    convert_user_type(core_user)
}

#[must_use]
pub(crate) fn convert_user_type(user: CoreUserType) -> UserType {
    match user {
        CoreUserType::Admin { id, roles } => UserType::Admin {
            id: i32::try_from(id).unwrap_or(i32::MAX),
            roles: roles.iter().map(convert_role).collect(),
        },
        CoreUserType::User {
            id,
            permissions,
            roles,
        } => UserType::User {
            id: i32::try_from(id).unwrap_or(i32::MAX),
            permissions: permissions.iter().map(convert_permission).collect(),
            roles: roles.iter().map(convert_role).collect(),
        },
        CoreUserType::Visitor => UserType::Visitor,
    }
}

const fn convert_role(role: CoreUserRole) -> UserRole {
    match role {
        CoreUserRole::Admin => UserRole::Admin,
        CoreUserRole::User => UserRole::User,
        CoreUserRole::Visitor => UserRole::Visitor,
    }
}

const fn convert_permission(permission: CoreUserPermission) -> UserPermission {
    match permission {
        CoreUserPermission::InstallExtensions => UserPermission::InstallExtensions,
        CoreUserPermission::InstallExternalExtensions => UserPermission::InstallExternalExtensions,
        CoreUserPermission::UninstallExtensions => UserPermission::UninstallExtensions,
        CoreUserPermission::DownloadChapters => UserPermission::DownloadChapters,
        CoreUserPermission::AccessNsfw => UserPermission::AccessNsfw,
        CoreUserPermission::ManageSettings => UserPermission::ManageSettings,
        CoreUserPermission::ManageUsers => UserPermission::ManageUsers,
        CoreUserPermission::ManageExtensionStores => UserPermission::ManageExtensionStores,
        CoreUserPermission::ManageSourcePreferences => UserPermission::ManageSourcePreferences,
        CoreUserPermission::ManageCache => UserPermission::ManageCache,
    }
}

fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    header_str(headers, &UPGRADE).is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
}

fn header_str<'a>(headers: &'a HeaderMap, name: &axum::http::HeaderName) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = header_str(headers, &COOKIE)?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == name
        {
            return Some(v.trim().to_owned());
        }
    }
    None
}

fn json_response<T: serde::Serialize>(value: &T) -> Response {
    let Ok(mut json) = serde_json::to_value(value) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    shape_errors(&mut json);
    if json.get("errors").is_some()
        && let Some(object) = json.as_object_mut()
        && object.get("data").is_some_and(serde_json::Value::is_null)
    {
        object.remove("data");
    }
    (
        StatusCode::OK,
        [(CONTENT_TYPE, "application/json")],
        json.to_string(),
    )
        .into_response()
}

fn promote_upload_queries(batch: BatchRequest) -> BatchRequest {
    match batch {
        BatchRequest::Single(request) => BatchRequest::Single(promote_upload_query(request)),
        BatchRequest::Batch(requests) => {
            BatchRequest::Batch(requests.into_iter().map(promote_upload_query).collect())
        }
    }
}

pub(crate) fn promote_upload_query(mut request: async_graphql::Request) -> async_graphql::Request {
    let Ok(document) = async_graphql::parser::parse_query(&request.query) else {
        return request;
    };
    let mut starts: Vec<usize> = document
        .operations
        .iter()
        .filter(|(_, op)| {
            op.node.ty == async_graphql::parser::types::OperationType::Query
                && op
                    .node
                    .variable_definitions
                    .iter()
                    .any(|var| is_upload_type(&var.node.var_type.node))
        })
        .filter_map(|(_, op)| byte_offset(&request.query, op.pos.line, op.pos.column))
        .filter(|&start| {
            request
                .query
                .get(start..)
                .is_some_and(|rest| rest.starts_with("query"))
        })
        .collect();
    starts.sort_unstable_by(|a, b| b.cmp(a));
    for start in starts {
        request
            .query
            .replace_range(start..start + "query".len(), "mutation");
    }
    request
}

fn is_upload_type(ty: &async_graphql::parser::types::Type) -> bool {
    match &ty.base {
        async_graphql::parser::types::BaseType::Named(name) => name.as_str() == "Upload",
        async_graphql::parser::types::BaseType::List(inner) => is_upload_type(inner),
    }
}

fn byte_offset(text: &str, line: usize, column: usize) -> Option<usize> {
    let line_start = if line <= 1 {
        0
    } else {
        text.match_indices('\n')
            .nth(line - 2)
            .map(|(index, _)| index + 1)?
    };
    text.get(line_start..)?
        .char_indices()
        .nth(column.checked_sub(1)?)
        .map(|(index, _)| line_start + index)
}
