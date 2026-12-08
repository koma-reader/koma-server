use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_graphql::futures_util::StreamExt;
use async_graphql::{Request, Schema};
use axum::Router;
use axum::http::{StatusCode, Uri};
use axum::response::IntoResponse;
use serde_json::{Value, json};

use super::Error;
use super::client::{WebUiClient, WebUiEndpoints, progress_percent};
use super::flavor::{UpdateState, WebUiChannel, WebUiFlavor};
use super::manager::{BUNDLED_WEBUI_TAG, WebInterface, WebUiPaths};
use super::web_interface::{extract_download, extract_version, local_md5_sum};
use crate::config::ServerConfig;
use crate::db;
use crate::graphql::api_user::info_mutation::InfoMutationRoot;
use crate::graphql::api_user::info_query::InfoQueryRoot;
use crate::graphql::api_user::info_subscription::InfoSubscriptionRoot;
use crate::graphql::api_user::info_webui::WebUiControl;
use crate::graphql::auth::{UserRole, UserType};
use crate::graphql::context::{GraphQLContext, attach_request_data};
use crate::graphql::long_as_string::LongString;

const VERSION: &str = "r3600";
const OLDER: &str = "r3500";
const MAPPING: &str = r#"[{"uiVersion":"r3600","serverVersion":"r2000"}]"#;
const RELEASE: &str = r#"{"tag_name":"r3700"}"#;
const OK: StatusCode = StatusCode::OK;

type Routes = HashMap<String, (StatusCode, Vec<u8>)>;
type TestSchema = Schema<InfoQueryRoot, InfoMutationRoot, InfoSubscriptionRoot>;

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

fn temp(name: &str) -> PathBuf {
    let index = NEXT_DIR.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "suwayomi-webui-manager-{name}-{}-{index}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn entries(version: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "index.html",
            "<html><head></head><body>app</body></html>".to_owned(),
        ),
        ("assets/app.js", "console.log(1)".to_owned()),
        ("revision", version.to_owned()),
    ]
}

fn webui_zip(version: &str) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, body) in entries(version) {
        writer.start_file(name, options).unwrap();
        writer.write_all(body.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn md5_of(zip: &[u8]) -> String {
    let dir = temp("md5");
    let zip_path = dir.join("source.zip");
    std::fs::write(&zip_path, zip).unwrap();
    let extracted = dir.join("extracted");
    extract_download(&zip_path, &extracted).unwrap();
    local_md5_sum(&extracted).unwrap()
}

fn install(root: &Path, version: &str) {
    for (name, body) in entries(version) {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
    }
}

fn route(
    path: &str,
    status: StatusCode,
    body: impl Into<Vec<u8>>,
) -> (String, (StatusCode, Vec<u8>)) {
    (path.to_owned(), (status, body.into()))
}

fn release_routes(zip: &[u8]) -> Routes {
    HashMap::from([
        route("/mapping.json", OK, MAPPING),
        route("/release.json", OK, RELEASE),
        route(
            &format!("/repo/releases/download/{VERSION}/md5sum"),
            OK,
            md5_of(zip),
        ),
        route(
            &format!("/repo/releases/download/{VERSION}/Suwayomi-WebUI-{VERSION}.zip"),
            OK,
            zip.to_vec(),
        ),
    ])
}

struct Server {
    origin: String,
    hits: Arc<AtomicUsize>,
}

async fn serve(routes: Routes) -> Server {
    let routes = Arc::new(routes);
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new().fallback({
        let routes = Arc::clone(&routes);
        let hits = Arc::clone(&hits);
        move |uri: Uri| {
            let routes = Arc::clone(&routes);
            let hits = Arc::clone(&hits);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                match routes.get(uri.path()) {
                    Some((status, body)) => (*status, body.clone()).into_response(),
                    None => StatusCode::NOT_FOUND.into_response(),
                }
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    Server {
        origin: format!("http://{addr}"),
        hits,
    }
}

fn endpoints(origin: &str) -> WebUiEndpoints {
    WebUiEndpoints {
        repo_url: format!("{origin}/repo"),
        mapping_url: format!("{origin}/mapping.json"),
        release_url: format!("{origin}/release.json"),
    }
}

fn unreachable() -> WebUiEndpoints {
    endpoints("http://127.0.0.1:9")
}

fn config_in(dir: &Path) -> Arc<ServerConfig> {
    Arc::new(ServerConfig::open(dir, HashMap::new()).unwrap())
}

fn manager_from(
    config: Arc<ServerConfig>,
    dir: &Path,
    endpoints: WebUiEndpoints,
    bundled: Option<PathBuf>,
) -> WebInterface {
    std::fs::create_dir_all(dir.join("tmp")).unwrap();
    let paths = WebUiPaths {
        web_ui_root: dir.join("webui"),
        web_ui_serve: dir.join("serve"),
        tmp_dir: dir.join("tmp"),
        bundled_zip: bundled,
        prefs_file: Some(dir.join("prefs.json")),
    };
    let client = WebUiClient::with_endpoints(reqwest::Client::new(), endpoints, Duration::ZERO);
    WebInterface::new(config, paths, client)
}

fn manager_in(dir: &Path, endpoints: WebUiEndpoints) -> (WebInterface, Arc<ServerConfig>) {
    let config = config_in(dir);
    (
        manager_from(Arc::clone(&config), dir, endpoints, None),
        config,
    )
}

fn served_index(manager: &WebInterface) -> String {
    let root = manager.served_root().unwrap();
    std::fs::read_to_string(Path::new(&root).join("index.html")).unwrap()
}

fn build_schema(manager: &WebInterface) -> TestSchema {
    let web: Arc<dyn WebUiControl> = Arc::new(manager.clone());
    Schema::build(InfoQueryRoot, InfoMutationRoot, InfoSubscriptionRoot)
        .register_output_type::<LongString>()
        .data(web)
        .finish()
}

fn admin() -> UserType {
    UserType::Admin {
        id: 1,
        roles: vec![UserRole::Admin],
    }
}

async fn gql(schema: &TestSchema, user: UserType, query: &str) -> Value {
    let db = Arc::new(db::open(":memory:").await.unwrap());
    let request = attach_request_data(Request::new(query), GraphQLContext::new(db, user));
    serde_json::to_value(schema.execute(request).await).unwrap()
}

async fn poll_status(schema: &TestSchema, state: &str) -> Value {
    let mut response = Value::Null;
    for _ in 0..500 {
        response = gql(
            schema,
            admin(),
            "{ getWebUIUpdateStatus { state progress info { tag } } }",
        )
        .await;
        if response["data"]["getWebUIUpdateStatus"]["state"] == state {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    response
}

#[test]
fn version_parsing_matches_kotlin_for_negative_and_release_tags() {
    assert_eq!(extract_version("r-1").unwrap(), -1);
    assert_eq!(extract_version("r3518").unwrap(), 3518);
    assert_eq!(extract_version(BUNDLED_WEBUI_TAG).unwrap(), 3518);
}

#[test]
fn progress_percent_matches_kotlin_float_math() {
    let expected = [
        ((1024, 3000), 34),
        ((1, 3), 33),
        ((2, 3), 66),
        ((29, 100), 29),
        ((58, 200), 29),
        ((7, 100), 7),
        ((333, 1000), 33),
        ((999_999, 1_000_000), 99),
        ((5120, 7181), 71),
        ((3, 7), 42),
        ((10_000_000, 12_345_678), 81),
        ((57, 100), 57),
        ((1, 1), 100),
        ((0, 5), 0),
    ];
    for ((total, length), percent) in expected {
        assert_eq!(progress_percent(total, i64::from(length)), percent);
    }
    assert_eq!(progress_percent(1024, -1), -102_400);
}
#[tokio::test]
async fn about_reports_installed_tag_and_channel() {
    let dir = temp("about");
    let (manager, _) = manager_in(&dir, unreachable());
    install(&dir.join("webui"), VERSION);
    let about = manager.about().unwrap();
    assert_eq!(about.channel, WebUiChannel::Stable);
    assert_eq!(about.tag, VERSION);
    assert!(about.update_timestamp > 0);
}

#[tokio::test]
async fn about_fails_without_local_version_when_enabled() {
    let dir = temp("about-missing");
    let (manager, _) = manager_in(&dir, unreachable());
    assert!(matches!(manager.about(), Err(Error::FailedCurrentVersion)));
}

#[tokio::test]
async fn about_is_allowed_without_version_when_disabled() {
    let dir = temp("about-disabled");
    let config = config_in(&dir);
    config.set("webUIEnabled", &json!(false)).unwrap();
    let manager = manager_from(config, &dir, unreachable(), None);
    assert_eq!(manager.about().unwrap().tag, "r-1");
}

#[tokio::test]
async fn status_starts_idle_with_configured_channel() {
    let dir = temp("status-initial");
    let config = config_in(&dir);
    config.set("webUIChannel", &json!("PREVIEW")).unwrap();
    let manager = manager_from(config, &dir, unreachable(), None);
    let status = manager.status();
    assert_eq!(status.info.channel, WebUiChannel::Preview);
    assert_eq!(status.info.tag, "");
    assert_eq!(status.state, UpdateState::Idle);
    assert_eq!(status.progress, 0);
}

#[tokio::test]
async fn flavor_reads_configured_value_and_defaults_unknown() {
    let dir = temp("flavor");
    let config = config_in(&dir);
    let manager = manager_from(Arc::clone(&config), &dir, unreachable(), None);
    assert_eq!(manager.flavor(), WebUiFlavor::Webui);
    config.set("webUIFlavor", &json!("VUI")).unwrap();
    assert_eq!(manager.flavor(), WebUiFlavor::Vui);
    config.set("webUIFlavor", &json!("bogus")).unwrap();
    assert_eq!(manager.flavor(), WebUiFlavor::Webui);
}

#[tokio::test]
async fn progress_broadcast_is_sampled_and_immediate_updates_clear_it() {
    let dir = temp("sampling");
    let (manager, _) = manager_in(&dir, unreachable());
    manager.emit(VERSION, UpdateState::Downloading, 10, false);
    manager.emit(VERSION, UpdateState::Downloading, 40, false);
    assert_eq!(manager.status().progress, 0);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(manager.status().progress, 40);
    manager.emit(VERSION, UpdateState::Downloading, 70, false);
    manager.emit(VERSION, UpdateState::Finished, 100, true);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(manager.status().state, UpdateState::Finished);
    assert_eq!(manager.status().progress, 100);
}

#[tokio::test]
async fn status_stream_yields_current_value_first() {
    let dir = temp("stream");
    let (manager, _) = manager_in(&dir, unreachable());
    let mut stream = manager.status_stream();
    let first = stream.next().await.unwrap();
    assert_eq!(first.state, UpdateState::Idle);
    manager.emit(VERSION, UpdateState::Finished, 100, true);
    let next = stream.next().await.unwrap();
    assert_eq!(next.state, UpdateState::Finished);
    assert_eq!(next.info.tag, VERSION);
}

#[tokio::test]
async fn is_update_available_reports_newer_mapped_version() {
    let dir = temp("update-available");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    let (version, available) = manager
        .is_update_available(WebUiFlavor::Webui, true)
        .await
        .unwrap();
    assert_eq!(version, VERSION);
    assert!(available);
}

#[tokio::test]
async fn is_update_available_swallows_errors_without_raise() {
    let dir = temp("update-swallow");
    let server = serve(HashMap::new()).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    let result = manager
        .is_update_available(WebUiFlavor::Webui, false)
        .await
        .unwrap();
    assert_eq!(result, (String::new(), false));
    let raised = manager.is_update_available(WebUiFlavor::Webui, true).await;
    assert!(matches!(raised, Err(Error::Http(_))));
}

#[tokio::test]
async fn bundled_channel_uses_bundled_tag_without_network() {
    let dir = temp("bundled-channel");
    let config = config_in(&dir);
    config.set("webUIChannel", &json!("BUNDLED")).unwrap();
    let manager = manager_from(config, &dir, unreachable(), None);
    let (version, available) = manager
        .is_update_available(WebUiFlavor::Webui, true)
        .await
        .unwrap();
    assert_eq!(version, BUNDLED_WEBUI_TAG);
    assert!(available);
}

#[tokio::test]
async fn setup_installs_latest_when_nothing_is_installed() {
    let dir = temp("setup-fresh");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    manager.setup_web_ui().await.unwrap();
    let installed = std::fs::read_to_string(dir.join("webui").join("revision")).unwrap();
    assert_eq!(installed, VERSION);
    let status = manager.status();
    assert_eq!(status.state, UpdateState::Finished);
    assert_eq!(status.info.tag, VERSION);
    assert_eq!(status.progress, 100);
    assert!(served_index(&manager).contains("app"));
}

#[tokio::test]
async fn setup_keeps_valid_install_without_download() {
    let dir = temp("setup-valid");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    install(&dir.join("webui"), VERSION);
    manager.setup_web_ui().await.unwrap();
    assert_eq!(manager.status().state, UpdateState::Idle);
    assert!(manager.served_root().is_some());
}

#[tokio::test]
async fn setup_repairs_an_invalid_install() {
    let dir = temp("setup-invalid");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    install(&dir.join("webui"), VERSION);
    std::fs::write(dir.join("webui").join("index.html"), "tampered").unwrap();
    manager.setup_web_ui().await.unwrap();
    assert_eq!(manager.status().state, UpdateState::Finished);
    let index = std::fs::read_to_string(dir.join("webui").join("index.html")).unwrap();
    assert!(index.contains("body>app"));
}

#[tokio::test]
async fn setup_updates_a_valid_older_install_during_check() {
    let dir = temp("setup-update");
    let zip = webui_zip(VERSION);
    let mut routes = release_routes(&zip);
    let older = md5_of(&webui_zip(OLDER));
    routes.insert(
        format!("/repo/releases/download/{OLDER}/md5sum"),
        (OK, older.into_bytes()),
    );
    let server = serve(routes).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    install(&dir.join("webui"), OLDER);
    manager.setup_web_ui().await.unwrap();
    let installed = std::fs::read_to_string(dir.join("webui").join("revision")).unwrap();
    assert_eq!(installed, VERSION);
    assert_eq!(manager.status().state, UpdateState::Finished);
}

#[tokio::test]
async fn setup_falls_back_to_bundled_zip_when_download_fails() {
    let dir = temp("setup-bundled");
    let bundled = dir.join("bundled.zip");
    std::fs::write(&bundled, webui_zip(BUNDLED_WEBUI_TAG)).unwrap();
    let server = serve(HashMap::from([
        route("/mapping.json", OK, MAPPING),
        route("/release.json", OK, RELEASE),
    ]))
    .await;
    let config = config_in(&dir);
    let manager = manager_from(config, &dir, endpoints(&server.origin), Some(bundled));
    manager.setup_web_ui().await.unwrap();
    let installed = std::fs::read_to_string(dir.join("webui").join("revision")).unwrap();
    assert_eq!(installed, BUNDLED_WEBUI_TAG);
    assert_eq!(manager.status().state, UpdateState::Error);
    assert_eq!(manager.about().unwrap().tag, BUNDLED_WEBUI_TAG);
}

#[tokio::test]
async fn setup_fails_without_download_or_bundled_zip() {
    let dir = temp("setup-fails");
    let server = serve(HashMap::from([
        route("/mapping.json", OK, MAPPING),
        route("/release.json", OK, RELEASE),
    ]))
    .await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    let result = manager.setup_web_ui().await;
    assert!(matches!(result, Err(Error::UnableToSetup)));
    assert_eq!(manager.status().state, UpdateState::Error);
}

#[tokio::test]
async fn setup_custom_flavor_only_serves_the_existing_install() {
    let dir = temp("setup-custom");
    let config = config_in(&dir);
    config.set("webUIFlavor", &json!("CUSTOM")).unwrap();
    let manager = manager_from(config, &dir, unreachable(), None);
    install(&dir.join("webui"), VERSION);
    manager.setup_web_ui().await.unwrap();
    assert!(served_index(&manager).contains("app"));
    assert_eq!(manager.status().state, UpdateState::Idle);
}

#[tokio::test]
async fn setup_does_nothing_when_web_ui_is_disabled() {
    let dir = temp("setup-disabled");
    let config = config_in(&dir);
    config.set("webUIEnabled", &json!(false)).unwrap();
    let manager = manager_from(config, &dir, unreachable(), None);
    manager.setup_web_ui().await.unwrap();
    assert!(manager.served_root().is_none());
    assert_eq!(manager.status().state, UpdateState::Idle);
}

#[tokio::test]
async fn setup_serves_under_configured_subpath() {
    let dir = temp("setup-subpath");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let config = config_in(&dir);
    config.set("webUISubpath", &json!("/manga")).unwrap();
    let manager = manager_from(config, &dir, endpoints(&server.origin), None);
    install(&dir.join("webui"), VERSION);
    manager.setup_web_ui().await.unwrap();
    assert!(served_index(&manager).contains("<base href=\"/manga/\">"));
}

#[tokio::test]
async fn serve_fails_without_web_ui_root() {
    let dir = temp("serve-missing");
    let (manager, _) = manager_in(&dir, unreachable());
    assert!(manager.serve().is_err());
}

#[tokio::test]
async fn start_download_installs_and_serves_in_background() {
    let dir = temp("start-download");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    let schema = build_schema(&manager);
    manager.start_download(WebUiFlavor::Webui, VERSION);
    let status = poll_status(&schema, "FINISHED").await;
    assert_eq!(
        status["data"]["getWebUIUpdateStatus"]["info"]["tag"],
        VERSION
    );
    assert!(manager.served_root().is_some());
}

#[tokio::test]
async fn invalid_download_reports_error_status() {
    let dir = temp("invalid-download");
    let zip = webui_zip(VERSION);
    let mut routes = release_routes(&zip);
    routes.insert(
        format!("/repo/releases/download/{VERSION}/md5sum"),
        (OK, md5_of(&webui_zip("r9999")).into_bytes()),
    );
    let server = serve(routes).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    let schema = build_schema(&manager);
    manager.start_download(WebUiFlavor::Webui, VERSION);
    let status = poll_status(&schema, "ERROR").await;
    assert_eq!(status["data"]["getWebUIUpdateStatus"]["state"], "ERROR");
    assert_eq!(
        status["data"]["getWebUIUpdateStatus"]["info"]["tag"],
        VERSION
    );
}

#[tokio::test]
async fn download_zip_reports_increasing_progress_to_100() {
    let dir = temp("progress");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let client = WebUiClient::with_endpoints(
        reqwest::Client::new(),
        endpoints(&server.origin),
        Duration::ZERO,
    );
    let zip_path = dir.join("Suwayomi-WebUI-r3600.zip");
    let seen = Mutex::new(Vec::new());
    client
        .download_zip(WebUiFlavor::Webui, VERSION, &zip_path, &|percent: i32| {
            seen.lock().unwrap().push(percent);
        })
        .await
        .unwrap();
    let values = seen.into_inner().unwrap();
    assert_eq!(values.last(), Some(&100));
    assert!(values.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[tokio::test]
async fn fetch_server_mapping_is_cached_per_flavor() {
    let server = serve(HashMap::from([route("/mapping.json", OK, MAPPING)])).await;
    let client = WebUiClient::with_endpoints(
        reqwest::Client::new(),
        endpoints(&server.origin),
        Duration::ZERO,
    );
    let first = client
        .fetch_server_mapping(WebUiFlavor::Webui)
        .await
        .unwrap();
    let second = client
        .fetch_server_mapping(WebUiFlavor::Webui)
        .await
        .unwrap();
    assert_eq!(first, second);
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn fetch_md5_retries_then_gives_up() {
    let server = serve(HashMap::new()).await;
    let client = WebUiClient::with_endpoints(
        reqwest::Client::new(),
        endpoints(&server.origin),
        Duration::ZERO,
    );
    let result = client.fetch_md5(WebUiFlavor::Webui, VERSION).await;
    assert!(result.is_err());
    assert_eq!(server.hits.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn graphql_about_and_check_require_auth() {
    let dir = temp("gql-auth");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    install(&dir.join("webui"), VERSION);
    let schema = build_schema(&manager);
    let visitor = gql(&schema, UserType::Visitor, "{ aboutWebUI { tag } }").await;
    assert!(visitor["errors"].is_array());
    assert!(visitor["data"]["aboutWebUI"].is_null());
    let about = gql(
        &schema,
        admin(),
        "{ aboutWebUI { channel tag updateTimestamp } }",
    )
    .await;
    assert_eq!(about["data"]["aboutWebUI"]["channel"], "STABLE");
    assert_eq!(about["data"]["aboutWebUI"]["tag"], VERSION);
    assert!(about["data"]["aboutWebUI"]["updateTimestamp"].is_string());
}

#[tokio::test]
async fn graphql_update_reports_downloading_then_finished_and_reset() {
    let dir = temp("gql-update");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let (manager, _) = manager_in(&dir, endpoints(&server.origin));
    let schema = build_schema(&manager);
    let check = gql(
        &schema,
        admin(),
        "{ checkForWebUIUpdate { channel tag updateAvailable } }",
    )
    .await;
    assert_eq!(
        check["data"]["checkForWebUIUpdate"],
        json!({"channel": "STABLE", "tag": VERSION, "updateAvailable": true})
    );
    let update = gql(
        &schema,
        admin(),
        "mutation { updateWebUI(input: {}) { updateStatus { state info { tag } } } }",
    )
    .await;
    assert_eq!(
        update["data"]["updateWebUI"]["updateStatus"]["state"],
        "DOWNLOADING"
    );
    let finished = poll_status(&schema, "FINISHED").await;
    assert_eq!(finished["data"]["getWebUIUpdateStatus"]["progress"], 100);
    let after = gql(
        &schema,
        admin(),
        "{ checkForWebUIUpdate { tag updateAvailable } }",
    )
    .await;
    assert_eq!(
        after["data"]["checkForWebUIUpdate"]["updateAvailable"],
        false
    );
    let reset = gql(
        &schema,
        admin(),
        "mutation { resetWebUIUpdateStatus { state progress info { tag } } }",
    )
    .await;
    assert_eq!(reset["data"]["resetWebUIUpdateStatus"]["state"], "IDLE");
}

#[tokio::test]
async fn graphql_update_returns_current_status_while_downloading() {
    let dir = temp("gql-busy");
    let (manager, _) = manager_in(&dir, unreachable());
    let schema = build_schema(&manager);
    manager.emit(VERSION, UpdateState::Downloading, 5, true);
    let update = gql(
        &schema,
        admin(),
        "mutation { updateWebUI(input: {clientMutationId: \"abc\"}) { clientMutationId updateStatus { state progress } } }",
    )
    .await;
    assert_eq!(update["data"]["updateWebUI"]["clientMutationId"], "abc");
    assert_eq!(
        update["data"]["updateWebUI"]["updateStatus"]["state"],
        "DOWNLOADING"
    );
    assert_eq!(update["data"]["updateWebUI"]["updateStatus"]["progress"], 5);
}

#[tokio::test]
async fn graphql_reset_is_rejected_while_downloading() {
    let dir = temp("gql-reset");
    let (manager, _) = manager_in(&dir, unreachable());
    let schema = build_schema(&manager);
    manager.emit(VERSION, UpdateState::Downloading, 5, true);
    let reset = gql(
        &schema,
        admin(),
        "mutation { resetWebUIUpdateStatus { state } }",
    )
    .await;
    let message = reset["errors"][0]["message"].as_str().unwrap_or_default();
    assert!(message.contains("Status reset is not allowed"));
}

#[tokio::test]
async fn graphql_status_subscription_starts_with_current_status() {
    let dir = temp("gql-subscription");
    let (manager, _) = manager_in(&dir, unreachable());
    let schema = build_schema(&manager);
    let request = attach_request_data(
        Request::new(
            "subscription { webUIUpdateStatusChange { state progress info { channel tag } } }",
        ),
        GraphQLContext::new(Arc::new(db::open(":memory:").await.unwrap()), admin()),
    );
    let mut stream = schema.execute_stream(request);
    let first = serde_json::to_value(stream.next().await.unwrap()).unwrap();
    assert_eq!(first["data"]["webUIUpdateStatusChange"]["state"], "IDLE");
    assert_eq!(
        first["data"]["webUIUpdateStatusChange"]["info"]["channel"],
        "STABLE"
    );
}
#[tokio::test]
async fn preferences_persist_across_manager_restarts() {
    let dir = temp("prefs-persist");
    let zip = webui_zip(VERSION);
    let server = serve(release_routes(&zip)).await;
    let (manager, config) = manager_in(&dir, endpoints(&server.origin));
    manager.setup_web_ui().await.unwrap();
    let before = manager.about().unwrap().update_timestamp;
    let restarted = manager_from(config, &dir, endpoints(&server.origin), None);
    assert_eq!(restarted.about().unwrap().update_timestamp, before);
}

#[tokio::test]
async fn concurrent_start_download_runs_only_once() {
    let dir = temp("concurrent-download");
    let zip = webui_zip(VERSION);
    let zip_path = format!("/repo/releases/download/{VERSION}/Suwayomi-WebUI-{VERSION}.zip");
    let routes = Arc::new(release_routes(&zip));
    let zip_hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new().fallback({
        let routes = Arc::clone(&routes);
        let zip_hits = Arc::clone(&zip_hits);
        let zip_path = zip_path.clone();
        move |uri: Uri| {
            let routes = Arc::clone(&routes);
            let zip_hits = Arc::clone(&zip_hits);
            let zip_path = zip_path.clone();
            async move {
                if uri.path() == zip_path {
                    zip_hits.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                match routes.get(uri.path()) {
                    Some((status, body)) => (*status, body.clone()).into_response(),
                    None => StatusCode::NOT_FOUND.into_response(),
                }
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let origin = format!("http://{addr}");
    let (manager, _) = manager_in(&dir, endpoints(&origin));
    let schema = build_schema(&manager);
    manager.start_download(WebUiFlavor::Webui, VERSION);
    manager.start_download(WebUiFlavor::Webui, VERSION);
    let status = poll_status(&schema, "FINISHED").await;
    assert_eq!(status["data"]["getWebUIUpdateStatus"]["state"], "FINISHED");
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(zip_hits.load(Ordering::SeqCst), 1);
}

#[test]
fn parallel_streaming_md5_matches_sequential_reference() {
    let dir = temp("parallel-md5");
    let mut paths = Vec::new();
    for idx in 0..24 {
        let path = dir.join(format!("sub-{}/file-{idx:02}.bin", idx % 4));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let size = if idx == 0 { 40_000 } else { idx * 137 + 11 };
        let payload: Vec<u8> = (0..size)
            .map(|offset| u8::try_from((offset + idx) % 251).unwrap())
            .collect();
        std::fs::write(&path, payload).unwrap();
        paths.push(path);
    }
    paths.sort_by(|left, right| left.to_string_lossy().cmp(&right.to_string_lossy()));
    let mut expected_concat = String::new();
    for path in &paths {
        expected_concat.push_str(&crate::util::lang::md5(&std::fs::read(path).unwrap()));
    }
    let expected = crate::util::lang::md5_str(&expected_concat);
    assert_eq!(local_md5_sum(&dir).unwrap(), expected);
}

#[test]
fn direct_serve_avoids_copy_without_subpath_and_preserves_original_with_subpath() {
    let dir = temp("direct-serve");
    let root = dir.join("webui");
    let serve_empty = dir.join("serve-empty");
    let serve_sub = dir.join("serve-sub");
    install(&root, VERSION);
    let served_direct =
        super::web_interface::create_servable_root(&root, &serve_empty, "").unwrap();
    assert!(!serve_empty.exists());
    assert_eq!(
        std::fs::canonicalize(&served_direct).unwrap(),
        std::fs::canonicalize(&root).unwrap()
    );
    let served_with_subpath =
        super::web_interface::create_servable_root(&root, &serve_sub, "/manga").unwrap();
    let served_index =
        std::fs::read_to_string(Path::new(&served_with_subpath).join("index.html")).unwrap();
    let original_index = std::fs::read_to_string(root.join("index.html")).unwrap();
    assert!(served_index.contains("<base href=\"/manga/\">"));
    assert!(!original_index.contains("<base href="));
}

#[tokio::test]
async fn sampler_never_overwrites_finished_or_error_status() {
    let dir = temp("sampler-monotonic");
    let (manager, _) = manager_in(&dir, unreachable());
    manager.emit(VERSION, UpdateState::Downloading, 50, false);
    manager.emit(VERSION, UpdateState::Finished, 100, true);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(manager.status().state, UpdateState::Finished);
    assert_eq!(manager.status().progress, 100);
    manager.emit(VERSION, UpdateState::Downloading, 60, false);
    manager.emit(VERSION, UpdateState::Error, 0, true);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(manager.status().state, UpdateState::Error);
    assert_eq!(manager.status().progress, 0);
}

#[tokio::test]
async fn local_webui_boot_does_not_block_on_slow_github() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let staller = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _hold = stream;
                tokio::time::sleep(Duration::from_secs(30)).await;
            });
        }
    });
    let dir = temp("boot-nonblocking");
    install(&dir.join("webui"), VERSION);
    let config = config_in(&dir);
    let scope = crate::lifecycle::TaskScope::new();
    std::fs::create_dir_all(dir.join("tmp")).unwrap();
    let paths = WebUiPaths {
        web_ui_root: dir.join("webui"),
        web_ui_serve: dir.join("serve"),
        tmp_dir: dir.join("tmp"),
        bundled_zip: None,
        prefs_file: Some(dir.join("prefs.json")),
    };
    let client = WebUiClient::with_endpoints(
        reqwest::Client::new(),
        endpoints(&format!("http://{addr}")),
        Duration::ZERO,
    );
    let manager = WebInterface::with_scope(config, paths, client, scope.clone());
    let needs_sync = tokio::time::timeout(Duration::from_millis(500), manager.prepare_web_ui())
        .await
        .expect("local WebUI boot should not block on slow GitHub")
        .unwrap();
    assert!(needs_sync);
    assert!(manager.served_root().is_some());
    manager.spawn_background_sync();
    assert!(scope.drain(Duration::from_secs(2)).await);
    staller.abort();
}
