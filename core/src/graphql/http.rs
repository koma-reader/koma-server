use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use async_graphql::parser::{
    parse_query,
    types::{ExecutableDocument, OperationType},
};
use async_graphql::{
    BatchRequest, BatchResponse, ObjectType, Request, Schema, SubscriptionType, UploadValue,
    Variables,
};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{
    DefaultBodyLimit, Extension, FromRequest, Multipart, Path, Query, State, WebSocketUpgrade,
};
use axum::http::header::{
    AUTHORIZATION, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, UPGRADE,
};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Deserialize, Serialize, Serializer};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::db::Database;

use super::auth::{UserPermission, UserRole, UserType};
use super::context::{GraphQLContext, UploadStore, attach_request_data};
use super::errors::{HttpErrors, NO_LOCATIONS, missing_variable_errors};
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
const MAX_JSON_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_MULTIPART_BODY_BYTES: usize = 512 * 1024 * 1024;
const MAX_STORED_FILES: usize = 128;

#[derive(Clone, Debug)]
pub struct StoredFile {
    pub path: PathBuf,
    pub filename: String,
    expires_at: Instant,
}

#[derive(Debug)]
struct TempFolder {
    path: PathBuf,
    owned: bool,
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        if self.owned {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

#[derive(Clone, Debug)]
pub struct TemporaryFileStorage {
    folder: Arc<TempFolder>,
    files: Arc<RwLock<HashMap<String, StoredFile>>>,
}

impl TemporaryFileStorage {
    pub fn new() -> std::io::Result<Self> {
        let folder = std::env::temp_dir().join(format!("Tachidesk-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder)?;
        Ok(Self {
            folder: Arc::new(TempFolder {
                path: folder,
                owned: true,
            }),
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
        self.sweep_expired();
        let token = generate_token(filename)?;
        let file = self.folder.path.join(&token);
        if !file.starts_with(&self.folder.path) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("File {token} is not in temp folder"),
            ));
        }
        std::fs::write(&file, content)?;
        let stored = StoredFile {
            path: file,
            filename: filename.to_owned(),
            expires_at: Instant::now() + ttl,
        };
        let mut evicted = Vec::new();
        if let Ok(mut guard) = self.files.write() {
            while guard.len() >= MAX_STORED_FILES {
                let oldest = guard
                    .iter()
                    .min_by_key(|(_, entry)| entry.expires_at)
                    .map(|(k, _)| k.clone());
                let Some(key) = oldest else {
                    break;
                };
                if let Some(removed) = guard.remove(&key) {
                    evicted.push(removed.path);
                }
            }
            guard.insert(token.clone(), stored);
        }
        remove_paths(evicted);
        Ok(token)
    }

    fn sweep_expired(&self) {
        let now = Instant::now();
        let mut expired = Vec::new();
        if let Ok(mut guard) = self.files.write() {
            guard.retain(|_, entry| {
                if entry.expires_at <= now {
                    expired.push(entry.path.clone());
                    false
                } else {
                    true
                }
            });
        }
        remove_paths(expired);
    }

    #[must_use]
    pub fn retrieve_file(&self, token: &str) -> Option<StoredFile> {
        self.sweep_expired();
        let stored = self.files.read().ok()?.get(token)?.clone();
        if stored.expires_at <= Instant::now() {
            return None;
        }
        stored.path.exists().then_some(stored)
    }

    #[must_use]
    pub fn folder(&self) -> &std::path::Path {
        &self.folder.path
    }
}

fn remove_paths(paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            for path in paths {
                let _ = tokio::fs::remove_file(path).await;
            }
        });
    } else {
        for path in paths {
            let _ = std::fs::remove_file(path);
        }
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
    pub shutdown: CancellationToken,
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
            shutdown: self.shutdown.clone(),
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
        folder: Arc::new(TempFolder {
            path: std::env::temp_dir(),
            owned: false,
        }),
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
    graphql_router_for_state(GraphQLState {
        schema,
        db,
        config,
        jwt_secret,
        file_storage,
        sources,
        trackers,
        shutdown: CancellationToken::new(),
    })
}

pub fn graphql_router_for_state<Q, M, S>(state: GraphQLState<Q, M, S>) -> Router
where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    Router::new()
        .route(
            "/api/graphql",
            get(handle_get_or_ws::<Q, M, S>).post(handle_post::<Q, M, S>),
        )
        .route(
            "/api/graphql/files/backup/{file}",
            get(handle_retrieve_file::<Q, M, S>),
        )
        .layer(DefaultBodyLimit::max(MAX_MULTIPART_BODY_BYTES))
        .with_state(state)
}

async fn handle_get_or_ws<Q, M, S>(
    State(state): State<GraphQLState<Q, M, S>>,
    resolved: Option<Extension<crate::server::ResolvedUser>>,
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
        let user = request_user(
            resolved.as_ref(),
            &state,
            &headers,
            query.token.as_deref(),
        )
        .await;
        return ws::handle_ws_upgrade(upgrade, headers, state, user).into_response();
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
    let user = request_user(
        resolved.as_ref(),
        &state,
        &headers,
        query.token.as_deref(),
    )
    .await;
    let mut request = attach_request_data(
        request,
        GraphQLContext::new(Arc::clone(&state.db), user)
            .with_sources(state.sources.clone())
            .with_trackers(state.trackers.clone()),
    );
    let errors = prepare_query(&mut request, true);
    let response = if errors.is_empty() {
        state.schema.execute(request).await
    } else {
        async_graphql::Response::from_errors(errors)
    };
    json_response(&HttpResponse(&response))
}

async fn handle_post<Q, M, S>(
    State(state): State<GraphQLState<Q, M, S>>,
    resolved: Option<Extension<crate::server::ResolvedUser>>,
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

    let user = request_user(
        resolved.as_ref(),
        &state,
        &headers,
        query.token.as_deref(),
    )
    .await;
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
    let mut batch_request = {
        let gql_ctx = GraphQLContext::with_uploads(Arc::clone(&state.db), user, uploads)
            .with_sources(state.sources.clone())
            .with_trackers(state.trackers.clone());
        attach_batch_context(batch_request, &gql_ctx)
    };
    let errors = match &mut batch_request {
        BatchRequest::Single(request) => prepare_query(request, true),
        BatchRequest::Batch(requests) => {
            for request in requests {
                let _ = prepare_query(request, false);
            }
            Vec::new()
        }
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
    match &response {
        BatchResponse::Single(response) => json_response(&HttpResponse(response)),
        BatchResponse::Batch(responses) => json_response(&HttpBatch(responses)),
    }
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
    let Ok(bytes) = tokio::fs::read(&stored.path).await else {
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

fn content_length_exceeds(headers: &HeaderMap, limit: usize) -> bool {
    header_str(headers, &CONTENT_LENGTH)
        .and_then(|v| v.parse::<usize>().ok())
        .is_some_and(|len| len > limit)
}

fn is_length_limit_error(error: &axum::Error) -> bool {
    error.to_string().contains("length limit exceeded")
}

async fn parse_json_request(request: axum::extract::Request) -> Result<BatchRequest, Response> {
    if content_length_exceeds(request.headers(), MAX_JSON_BODY_BYTES) {
        return Err(StatusCode::PAYLOAD_TOO_LARGE.into_response());
    }
    let bytes = axum::body::to_bytes(request.into_body(), MAX_JSON_BODY_BYTES)
        .await
        .map_err(|err| {
            if is_length_limit_error(&err) {
                StatusCode::PAYLOAD_TOO_LARGE.into_response()
            } else {
                server_error()
            }
        })?;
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
    if content_length_exceeds(request.headers(), MAX_JSON_BODY_BYTES) {
        return Err(StatusCode::PAYLOAD_TOO_LARGE.into_response());
    }
    let bytes = axum::body::to_bytes(request.into_body(), MAX_JSON_BODY_BYTES)
        .await
        .map_err(|err| {
            if is_length_limit_error(&err) {
                StatusCode::PAYLOAD_TOO_LARGE.into_response()
            } else {
                StatusCode::BAD_REQUEST.into_response()
            }
        })?;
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
    if content_length_exceeds(request.headers(), MAX_MULTIPART_BODY_BYTES) {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let mut multipart = Multipart::from_request(request, &())
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)?;

    let mut operations: Option<String> = None;
    let mut map_raw: Option<String> = None;
    let mut parts: HashMap<String, UploadedPart> = HashMap::new();
    let mut guard = TempFileGuard { paths: Vec::new() };
    let mut total_bytes: usize = 0;

    while let Ok(Some(mut field)) = multipart.next_field().await {
        let Some(name) = field.name().map(str::to_owned) else {
            continue;
        };
        if name == "operations" {
            let text = field.text().await.map_err(|_| StatusCode::BAD_REQUEST)?;
            total_bytes = total_bytes.saturating_add(text.len());
            if total_bytes > MAX_MULTIPART_BODY_BYTES {
                return Err(StatusCode::PAYLOAD_TOO_LARGE);
            }
            operations = Some(text);
        } else if name == "map" {
            let text = field.text().await.map_err(|_| StatusCode::BAD_REQUEST)?;
            total_bytes = total_bytes.saturating_add(text.len());
            if total_bytes > MAX_MULTIPART_BODY_BYTES {
                return Err(StatusCode::PAYLOAD_TOO_LARGE);
            }
            map_raw = Some(text);
        } else {
            let filename = field
                .file_name()
                .map_or_else(|| name.clone(), str::to_owned);
            let content_type = field.content_type().map(str::to_owned);
            let temp_path = file_storage
                .folder()
                .join(format!("upload-{}", Uuid::new_v4()));
            let mut file = tokio::fs::File::create(&temp_path)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            guard.paths.push(temp_path.clone());
            let mut data = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|_| StatusCode::BAD_REQUEST)? {
                total_bytes = total_bytes.saturating_add(chunk.len());
                if total_bytes > MAX_MULTIPART_BODY_BYTES {
                    return Err(StatusCode::PAYLOAD_TOO_LARGE);
                }
                file.write_all(&chunk)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                data.extend_from_slice(&chunk);
            }
            file.flush()
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            parts.insert(
                name,
                UploadedPart {
                    filename,
                    content_type,
                    path: temp_path,
                    data: Bytes::from(data),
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

async fn request_user<Q, M, S>(
    resolved: Option<&Extension<crate::server::ResolvedUser>>,
    state: &GraphQLState<Q, M, S>,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> UserType {
    match resolved {
        Some(Extension(crate::server::ResolvedUser(user))) => convert_user_type(user.clone()),
        None => resolve_http_user(state, headers, query_token).await,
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

fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    header_str(headers, &UPGRADE).is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
}

fn header_str<'a>(headers: &'a HeaderMap, name: &axum::http::HeaderName) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}



const QUERY_CACHE_ENTRIES: usize = 128;
const QUERY_CACHE_MAX_QUERY_BYTES: usize = 16 * 1024;
type QueryCache = indexmap::IndexMap<String, Arc<ExecutableDocument>>;

static QUERY_CACHE: std::sync::LazyLock<std::sync::Mutex<QueryCache>> =
    std::sync::LazyLock::new(std::sync::Mutex::default);

fn cached_document(query: &str) -> Option<ExecutableDocument> {
    if query.len() > QUERY_CACHE_MAX_QUERY_BYTES {
        return parse_query(query).ok();
    }
    let cached = QUERY_CACHE
        .lock()
        .ok()
        .and_then(|cache| cache.get(query).cloned());
    if let Some(document) = cached {
        return Some((*document).clone());
    }
    let document = parse_query(query).ok()?;
    if document
        .operations
        .iter()
        .all(|(_, op)| op.node.ty == OperationType::Query)
    {
        let cached = Arc::new(document.clone());
        if let Ok(mut cache) = QUERY_CACHE.lock()
            && !cache.contains_key(query)
        {
            if cache.len() == QUERY_CACHE_ENTRIES {
                cache.shift_remove_index(0);
            }
            cache.insert(query.to_owned(), cached);
        }
    }
    Some(document)
}

fn prepare_query(request: &mut Request, check_variables: bool) -> Vec<async_graphql::ServerError> {
    let Some(document) = cached_document(&request.query) else {
        return Vec::new();
    };
    let errors = if check_variables {
        missing_variable_errors(&document, &request.variables)
    } else {
        Vec::new()
    };
    request.set_parsed_query(document);
    errors
}

struct HttpResponse<'a>(&'a async_graphql::Response);

impl Serialize for HttpResponse<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let response = self.0;
        if response.errors.is_empty() {
            return response.serialize(serializer);
        }
        let mut map = serializer.serialize_map(None)?;
        let errors = HttpErrors(&response.errors);
        if response.data == async_graphql::Value::Null {
            map.serialize_entry("errors", &errors)?;
            if !response.extensions.is_empty() {
                map.serialize_entry("extensions", &response.extensions)?;
            }
        } else {
            map.serialize_entry("data", &response.data)?;
            if !response.extensions.is_empty() {
                map.serialize_entry("extensions", &response.extensions)?;
            }
            map.serialize_entry("errors", &errors)?;
        }
        map.end()
    }
}

struct HttpBatch<'a>(&'a [async_graphql::Response]);

impl Serialize for HttpBatch<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
        for response in self.0 {
            if response.extensions.contains_key(NO_LOCATIONS) {
                #[derive(Serialize)]
                struct Entry<'a> {
                    data: &'a async_graphql::Value,
                    #[serde(skip_serializing_if = "<[_]>::is_empty")]
                    errors: &'a [async_graphql::ServerError],
                }
                seq.serialize_element(&Entry {
                    data: &response.data,
                    errors: &response.errors,
                })?;
            } else {
                seq.serialize_element(response)?;
            }
        }
        seq.end()
    }
}

fn json_response(value: &impl Serialize) -> Response {
    match serde_json::to_vec(value) {
        Ok(bytes) => (StatusCode::OK, [(CONTENT_TYPE, "application/json")], bytes).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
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

#[cfg(test)]
mod response_tests {
    use super::*;
    use async_graphql::{ErrorExtensionValues, PathSegment, Pos, ServerError, Value};

    #[test]
    fn graphql_http_single_preserves_data_and_error_key_order() {
        let data = Value::Object(indexmap::IndexMap::from([
            (async_graphql::Name::new("zeta"), Value::Null),
            (async_graphql::Name::new("alpha"), Value::Boolean(true)),
        ]));
        let pos = Pos { line: 1, column: 2 };
        let mut error = ServerError::new("field error", Some(pos));
        error.path.push(PathSegment::Field("zeta".to_owned()));
        let mut extensions = ErrorExtensionValues::default();
        extensions.set("code", "FAILURE");
        error.extensions = Some(extensions);
        let mut response = async_graphql::Response::new(data);
        response.errors.push(error);
        response
            .errors
            .push(ServerError::new("validation", Some(pos)));
        assert_eq!(
            serde_json::to_string(&HttpResponse(&response)).unwrap(),
            r#"{"data":{"zeta":null,"alpha":true},"errors":[{"message":"field error","locations":[{"line":1,"column":2}],"path":["zeta"],"extensions":{"code":"FAILURE"}},{"message":"validation","locations":[{"line":1,"column":2}],"extensions":{}}]}"#,
        );
    }

    #[test]
    fn graphql_http_single_shapes_loader_errors_and_batch_preserves_its_envelope() {
        let mut error = ServerError::new("missing row", Some(Pos { line: 1, column: 2 }));
        error.path.push(PathSegment::Field("manga".to_owned()));
        let mut extensions = ErrorExtensionValues::default();
        extensions.set(NO_LOCATIONS, true);
        error.extensions = Some(extensions);
        let response =
            async_graphql::Response::from_errors(vec![error]).extension("trace", Value::Null);
        assert_eq!(
            serde_json::to_string(&HttpResponse(&response)).unwrap(),
            r#"{"errors":[{"message":"missing row","path":["manga"]}],"extensions":{"trace":null}}"#,
        );
        assert_eq!(
            serde_json::to_string(&HttpBatch(&[response])).unwrap(),
            r#"[{"data":null,"extensions":{"trace":null},"errors":[{"message":"missing row","locations":[{"line":1,"column":2}],"path":["manga"],"extensions":{"noLocations":true}}]}]"#,
        );
    }
}
