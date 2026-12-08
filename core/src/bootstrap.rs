use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::db::Database;
use axum::Router;

use crate::backup::import::BackupImporter;
use crate::config::{self, ServerConfig};
use crate::db;
use crate::download::{ChapterLayout, DownloadConfig, DownloadQueue};
use crate::graphql::api_category::ImageCacheDirs;
use crate::graphql::api_track::{
    DynTransport, KoreaderSyncRuntime, ReqwestDynTransport, SyncStates,
};
use crate::graphql::api_user::info_query::ServerUpdateSource;
use crate::graphql::api_user::info_webui::WebUiControl;
use crate::graphql::api_user::user_mutation::JwtSecret;
use crate::graphql::api_user::webview_mutation::CacheDir;
use crate::graphql::http::{TemporaryFileStorage, graphql_router_for_schema};
use crate::graphql::schema::{AppSchema, schema_builder};
use crate::h2migrate;
use crate::local::LocalSource;
use crate::opds::controller::{OpdsDeps, opds_router};
use crate::opds::i18n::Localization;
use crate::pages::thumbnail::Dirs;
use crate::rest::{RestDeps, RestPaths, rest_router};
use crate::server::{ServerDeps, SessionStore, WebRoot, server_router, wrap};
use crate::shared_prefs::SharedPrefs;
use crate::source::SourceRegistry;
use crate::track::http::HttpClient;
use crate::track::manager::Trackers;
use crate::track::preferences::{FileStore, TrackerPreferences};
use crate::update::{UpdateConfig, Updater};
use crate::user::backfill;
use crate::user::jwt::persisted_secret;
use crate::webui::{WebInterface, WebUiClient, WebUiPaths};

pub type Overrides = HashMap<String, String>;

const DATABASE_FILE: &str = "database.turso.db";
const H2_FILE: &str = "database.mv.db";
const DEFAULT_PORT: u16 = 4567;
const BACKFILL_SAVED: u32 = 4;
const MIGRATIONS_DONE: u32 = 5;
const SESSION_IDLE: Duration = Duration::from_mins(30);

#[derive(Debug)]
pub struct BootError(String);

impl fmt::Display for BootError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for BootError {}

fn fail(step: &str, error: impl fmt::Display) -> BootError {
    BootError(format!("{step}: {error}"))
}

pub struct Running {
    pub router: Router,
    pub downloads: Arc<DownloadQueue>,
    pub port: u16,
    pub database: Arc<Database>,
}

#[must_use]
pub fn process_overrides() -> Overrides {
    config::system_properties(
        std::env::var("JAVA_TOOL_OPTIONS").ok().as_deref(),
        std::env::args(),
    )
}

fn text(config: &ServerConfig, key: &str) -> String {
    config
        .get_json(key)
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn number(config: &ServerConfig, key: &str) -> f64 {
    config
        .get_json(key)
        .and_then(|value| value.as_f64())
        .unwrap_or_default()
}

fn integer(config: &ServerConfig, key: &str) -> Option<u64> {
    config.get_json(key).and_then(|value| value.as_u64())
}

fn flag(config: &ServerConfig, key: &str) -> bool {
    config
        .get_json(key)
        .and_then(|value| value.as_bool())
        .unwrap_or_default()
}

fn path_setting(config: &ServerConfig, key: &str, fallback: PathBuf) -> PathBuf {
    let value = text(config, key);
    if value.trim().is_empty() {
        fallback
    } else {
        PathBuf::from(value)
    }
}

struct Layout {
    root: PathBuf,
    downloads: PathBuf,
    local: PathBuf,
    backups: PathBuf,
    extensions: PathBuf,
    cache: PathBuf,
    thumbnails_temp: PathBuf,
    manga_cache_temp: PathBuf,
    settings: PathBuf,
    web_ui_root: PathBuf,
    web_ui_serve: PathBuf,
}

impl Layout {
    fn new(root: &Path, config: &ServerConfig) -> Self {
        let temp = std::env::temp_dir().join("Tachidesk");
        Self {
            root: root.to_path_buf(),
            downloads: path_setting(config, "downloadsPath", root.join("downloads")),
            local: path_setting(config, "localSourcePath", root.join("local")),
            backups: path_setting(config, "backupPath", root.join("backups")),
            extensions: root.join("extensions"),
            cache: root.join("cache"),
            thumbnails_temp: temp.join("thumbnails"),
            manga_cache_temp: temp.join("manga-cache"),
            settings: root.join("settings"),
            web_ui_root: root.join("webUI"),
            web_ui_serve: temp.join("webUI-serve"),
        }
    }

    fn create_dirs(&self) -> Result<(), BootError> {
        let dirs = [
            &self.root,
            &self.downloads,
            &self.local,
            &self.backups,
            &self.extensions,
            &self.cache,
            &self.thumbnails_temp,
            &self.manga_cache_temp,
            &self.settings,
        ];
        for dir in dirs {
            fs::create_dir_all(dir).map_err(|error| fail("creating directories", error))?;
        }
        fs::create_dir_all(self.extensions.join("icon"))
            .map_err(|error| fail("creating directories", error))
    }

    fn thumbnail_downloads(&self) -> PathBuf {
        self.downloads.join("thumbnails")
    }

    fn chapter_layout(&self, sources: &Arc<SourceRegistry>) -> ChapterLayout {
        ChapterLayout {
            downloads: self.downloads.join("mangas"),
            cache: self.manga_cache_temp.clone(),
            sources: Arc::clone(sources),
        }
    }

    fn queue_file(&self) -> PathBuf {
        self.root.join("download-queue.json")
    }
}

async fn open_database(root: &Path) -> Result<Database, BootError> {
    let turso = root.join(DATABASE_FILE);
    let h2 = root.join(H2_FILE);
    if !turso.exists() && h2.exists() {
        let jar = installed_server_jar().ok_or_else(|| {
            fail(
                "H2 database",
                format!(
                    "found {}; the one-time migration needs the Suwayomi-Server jar (it bundles H2) next to this executable",
                    h2.display()
                ),
            )
        })?;
        h2migrate::migrate(&h2, &jar, &turso)
            .await
            .map_err(|error| fail("H2 migration", format!("{error:?}")))?;
    }
    let path = turso
        .to_str()
        .ok_or_else(|| fail("database path", "not UTF-8"))?;
    db::open(path)
        .await
        .map_err(|error| fail("opening the database", error))
}

fn installed_server_jar() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    h2migrate::find_server_jar(exe.parent()?)
}

struct Services {
    db: Arc<Database>,
    config: Arc<ServerConfig>,
    jwt: Arc<JwtSecret>,
    sources: Arc<SourceRegistry>,
    downloads: Arc<DownloadQueue>,
    download_config: Arc<DownloadConfig>,
    updater: Arc<Updater>,
    trackers: Arc<Trackers>,
    web_ui: Arc<dyn WebUiControl>,
    web_root: Option<Arc<WebRoot>>,
    sync: Arc<SyncStates>,
    koreader: Arc<KoreaderSyncRuntime>,
    backup: Arc<BackupImporter>,
    server_update: Arc<ServerUpdateSource>,
    image_dirs: Arc<ImageCacheDirs>,
    cache_dir: Arc<CacheDir>,
    files: TemporaryFileStorage,
    sessions: Arc<SessionStore>,
    localization: Arc<Localization>,
    http: reqwest::Client,
    layout: Layout,
}

impl Services {
    async fn build(
        db: Arc<Database>,
        config: Arc<ServerConfig>,
        layout: Layout,
        sources: Arc<SourceRegistry>,
    ) -> Result<Self, BootError> {
        let http = suwayomi_source_host::shared_http_client()
            .map_err(|error| fail("HTTP client", error))?
            .clone();
        let download_config = Arc::new(DownloadConfig {
            max_sources_in_parallel: integer(&config, "maxSourcesInParallel")
                .and_then(|value| usize::try_from(value).ok())
                .unwrap_or(6)
                .max(1),
            download_as_cbz: flag(&config, "downloadAsCbz"),
            downloads_root: layout.downloads.clone(),
            queue_file: layout.queue_file(),
            layout: layout.chapter_layout(&sources),
        });
        let downloads = Arc::new(DownloadQueue::new(
            db.as_ref().clone(),
            Arc::clone(&sources),
            (*download_config).clone(),
        ));
        let updater = Arc::new(Updater::new(
            db.as_ref().clone(),
            Arc::clone(&sources),
            UpdateConfig {
                global_update_interval_hours: number(&config, "globalUpdateInterval"),
                max_sources_in_parallel: download_config.max_sources_in_parallel,
            },
        ));
        let preferences = TrackerPreferences::new(Arc::new(
            FileStore::open(layout.settings.join("tracker.xml"))
                .map_err(|error| fail("tracker preferences", error))?,
        ));
        let jwt = persisted_secret(&layout.settings).map_err(|error| fail("JWT secret", error))?;
        let koreader = Arc::new(KoreaderSyncRuntime::shared(
            Arc::clone(&config),
            Arc::new(ReqwestDynTransport::new(http.clone())) as Arc<dyn DynTransport>,
            layout.downloads.clone(),
            std::env::consts::OS,
        ));
        let files = TemporaryFileStorage::new().map_err(|error| fail("temporary files", error))?;
        let localization =
            Localization::initialize().map_err(|error| fail("localization", error))?;
        let manager = Arc::new(WebInterface::new(
            Arc::clone(&config),
            WebUiPaths {
                web_ui_root: layout.web_ui_root.clone(),
                web_ui_serve: layout.web_ui_serve.clone(),
                tmp_dir: std::env::temp_dir(),
                bundled_zip: None,
                prefs_file: Some(layout.settings.join("webUI.json")),
            },
            WebUiClient::with_client(http.clone()),
        ));
        if let Err(error) = manager.setup_web_ui().await {
            eprintln!("WebUI setup failed: {error}");
        }
        let web_root = manager.served_root().map(|served| {
            let files = PathBuf::from(served);
            Arc::new(WebRoot {
                index: files.join("index.html"),
                files,
            })
        });
        let web_ui: Arc<dyn WebUiControl> = manager;
        Ok(Self {
            web_ui,
            web_root,
            jwt: Arc::new(JwtSecret(jwt)),
            sync: Arc::new(SyncStates::default()),
            backup: Arc::new(BackupImporter::default()),
            server_update: Arc::new(ServerUpdateSource::github(http.clone())),
            image_dirs: Arc::new(ImageCacheDirs {
                thumbnail_downloads_root: layout
                    .thumbnail_downloads()
                    .to_string_lossy()
                    .into_owned(),
                temp_thumbnail_cache_root: layout.thumbnails_temp.to_string_lossy().into_owned(),
                temp_manga_cache_root: layout.manga_cache_temp.to_string_lossy().into_owned(),
            }),
            cache_dir: Arc::new(CacheDir(layout.cache.clone())),
            files,
            sessions: Arc::new(SessionStore::new(SESSION_IDLE)),
            localization: Arc::new(localization),
            trackers: Arc::new(Trackers::new(
                HttpClient::with_client(http.clone()),
                preferences,
            )),
            db,
            config,
            sources,
            downloads,
            download_config,
            updater,
            koreader,
            http,
            layout,
        })
    }

    fn schema(&self) -> AppSchema {
        schema_builder()
            .data(Arc::clone(&self.downloads))
            .data(Arc::clone(&self.updater))
            .data(Arc::clone(&self.trackers))
            .data(Arc::clone(&self.sources))
            .data(Arc::clone(&self.config))
            .data(Arc::clone(&self.koreader))
            .data(Arc::clone(&self.jwt))
            .data(Arc::clone(&self.sync))
            .data(Arc::clone(&self.image_dirs))
            .data(Arc::clone(&self.backup))
            .data(Arc::clone(&self.server_update))
            .data(Arc::clone(&self.cache_dir))
            .data(Arc::clone(&self.web_ui))
            .data(Arc::new(self.files.clone()))
            .data(Arc::new(self.download_config.layout.clone()))
            .finish()
    }

    fn server_deps(&self) -> ServerDeps {
        ServerDeps {
            db: Arc::clone(&self.db),
            config: Arc::clone(&self.config),
            jwt_secret: Arc::from(self.jwt.0.as_str()),
            localization: Arc::clone(&self.localization),
            sessions: Arc::clone(&self.sessions),
            web_root: self.web_root.clone(),
        }
    }

    fn rest_deps(&self) -> RestDeps {
        RestDeps {
            db: Arc::clone(&self.db),
            config: Arc::clone(&self.config),
            jwt_secret: Arc::from(self.jwt.0.as_str()),
            sources: Arc::clone(&self.sources),
            http: self.http.clone(),
            localization: Arc::clone(&self.localization),
            paths: Arc::new(RestPaths {
                thumbnails: Dirs {
                    downloads: self
                        .layout
                        .thumbnail_downloads()
                        .to_string_lossy()
                        .into_owned(),
                    cache: self.layout.thumbnails_temp.to_string_lossy().into_owned(),
                },
                extension_icons: self
                    .layout
                    .extensions
                    .join("icon")
                    .to_string_lossy()
                    .into_owned(),
                downloads_root: self.layout.downloads.to_string_lossy().into_owned(),
                chapters: self.download_config.layout.clone(),
            }),
        }
    }

    fn api(&self) -> Router {
        let graphql = graphql_router_for_schema(
            self.schema(),
            Arc::clone(&self.db),
            Arc::clone(&self.config),
            self.jwt.0.clone(),
            self.files.clone(),
            Some(Arc::clone(&self.sources)),
            Some(Arc::clone(&self.trackers)),
        );
        let opds = opds_router(OpdsDeps {
            db: Arc::clone(&self.db),
            config: Arc::clone(&self.config),
            jwt_secret: self.jwt.0.clone(),
            download: Arc::clone(&self.download_config),
            registry: Arc::clone(&self.sources),
            koreader: Arc::clone(&self.koreader),
        });
        let server = self.server_deps();
        let routes = graphql
            .merge(rest_router(self.rest_deps()).reset_fallback())
            .merge(Router::new().nest("/api/opds/v1.2", opds.reset_fallback()))
            .merge(server_router(server.clone()));
        wrap(routes, server)
    }
}

async fn local_registry(
    layout: &Layout,
    config: Arc<ServerConfig>,
) -> Result<(SourceRegistry, crate::source::WasmExtensions), BootError> {
    let registry = SourceRegistry::new();
    registry.register(
        LocalSource::ID,
        Arc::new(LocalSource::new(layout.local.clone())),
    );
    registry.set_extensions_dir(layout.extensions.clone());
    registry.set_config(config);
    let extensions = crate::source::load_wasm_extensions(&registry, &layout.extensions)
        .await
        .map_err(|error| fail("wasm extensions", error))?;
    Ok((registry, extensions))
}

fn nested(router: Router, subpath: &str) -> Router {
    let trimmed = subpath.trim().trim_matches('/');
    if trimmed.is_empty() {
        router
    } else {
        Router::new().nest(&format!("/{trimmed}"), router)
    }
}

fn migrations(root: &Path) -> Result<(SharedPrefs, u32), BootError> {
    let prefs = SharedPrefs::open(root.join("settings").join("migrations.xml"))
        .map_err(|error| fail("settings/migrations.xml", error))?;
    let version = prefs
        .get("version")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    Ok((prefs, version))
}

fn save_backfill(root: &Path) -> Result<(), BootError> {
    let values = config::file_values(root).map_err(|error| fail("server.conf", error))?;
    fs::create_dir_all(root).map_err(|error| fail("data directory", error))?;
    backfill::save_user_settings_backfill_file(root, &values)
        .map_err(|error| fail("saving the user settings backfill", error))
}

async fn apply_backfill(
    root: &Path,
    db: &Database,
    mut prefs: SharedPrefs,
) -> Result<(), BootError> {
    backfill::apply_user_settings_backfill_file(root, &conn(db).await?)
        .await
        .map_err(|error| fail("applying the user settings backfill", error))?;
    prefs.set("version", MIGRATIONS_DONE.to_string());
    prefs
        .save()
        .map_err(|error| fail("settings/migrations.xml", error))
}

pub async fn start(settings: Overrides) -> Result<Running, BootError> {
    let root = config::root_dir(&settings);
    let (migration_prefs, version) = migrations(&root)?;
    if version < BACKFILL_SAVED {
        save_backfill(&root)?;
    }
    let config =
        Arc::new(ServerConfig::open(&root, settings).map_err(|error| fail("server.conf", error))?);
    let layout = Layout::new(&root, &config);
    layout.create_dirs()?;
    let db = Arc::new(open_database(&root).await?);
    if version < MIGRATIONS_DONE {
        apply_backfill(&root, &db, migration_prefs).await?;
    }
    let (registry, extensions) = local_registry(&layout, Arc::clone(&config)).await?;
    db::persist_wasm_extensions(&db.connection(), extensions)
        .await
        .map_err(|error| fail("wasm extensions", error))?;
    let sources = Arc::new(registry);
    let services = Services::build(db, Arc::clone(&config), layout, sources).await?;
    services
        .downloads
        .restore_and_resume_downloads()
        .await
        .map_err(|error| fail("resuming downloads", error))?;
    services.downloads.start().await;
    services
        .updater
        .schedule_update_task(number(&config, "globalUpdateInterval"));
    let port = integer(&config, "port")
        .and_then(|value| u16::try_from(value).ok())
        .unwrap_or(DEFAULT_PORT);
    let router = nested(services.api(), &text(&config, "webUISubpath"));
    Ok(Running {
        router,
        downloads: Arc::clone(&services.downloads),
        port,
        database: Arc::clone(&services.db),
    })
}

async fn conn(db: &Database) -> Result<crate::db::Connection, BootError> {
    db::connect(db)
        .await
        .map_err(|error| fail("connecting to the database", error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn start_builds_one_router_on_the_default_port() {
        let root = std::env::temp_dir().join(format!("suwayomi-boot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut settings = Overrides::new();
        settings.insert(
            format!("{}rootDir", config::PREFIX),
            root.to_string_lossy().into_owned(),
        );
        let running = start(settings).await.unwrap();
        assert_eq!(running.port, DEFAULT_PORT);
        assert!(root.join("server.conf").exists());
        assert!(root.join(DATABASE_FILE).exists());
    }

    fn settings_for(root: &Path) -> Overrides {
        let mut settings = Overrides::new();
        settings.insert(
            format!("{}rootDir", config::PREFIX),
            root.to_string_lossy().into_owned(),
        );
        settings.insert(
            format!("{}webUIEnabled", config::PREFIX),
            "false".to_owned(),
        );
        settings
    }

    #[tokio::test]
    async fn start_moves_old_global_settings_into_user_settings() {
        let root =
            std::env::temp_dir().join(format!("suwayomi-boot-backfill-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let old = config::REFERENCE.replace(
            "server.kcefEnabled",
            "server.opdsItemsPerPage = 50\nserver.autoDownloadNewChapters = true\nserver.kcefEnabled",
        );
        fs::write(root.join("server.conf"), old).unwrap();
        start(settings_for(&root)).await.unwrap();
        let upgraded = fs::read_to_string(root.join("server.conf")).unwrap();
        assert!(!upgraded.contains("opdsItemsPerPage"));
        let db = open_database(&root).await.unwrap();
        let conn = db::connect(&db).await.unwrap();
        let mut rows = conn
            .query(
                "SELECT key, value FROM usersettings WHERE user_id = 1 ORDER BY key",
                (),
            )
            .await
            .unwrap();
        let mut stored = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            stored.push((row.get::<String>(0).unwrap(), row.get::<String>(1).unwrap()));
        }
        assert_eq!(
            stored,
            vec![
                ("autoDownloadNewChapters".to_owned(), "true".to_owned()),
                ("opdsItemsPerPage".to_owned(), "50".to_owned()),
            ]
        );
        let prefs = fs::read_to_string(root.join("settings").join("migrations.xml")).unwrap();
        assert!(prefs.contains("<entry key=\"version\">5</entry>"));
        assert!(
            !root
                .join(backfill::USER_SETTINGS_BACKFILL_FILENAME)
                .exists()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn start_stores_the_jwt_secret_in_settings() {
        let root = std::env::temp_dir().join(format!("suwayomi-boot-jwt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        start(settings_for(&root)).await.unwrap();
        let stored = fs::read_to_string(root.join("settings").join("jwt.xml")).unwrap();
        assert!(stored.contains("<entry key=\"jwt_key\">"));
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn fetch_chapter_pages_reaches_the_chapter_layout() {
        use axum::body::Body;
        use axum::http::Request as HttpRequest;
        use tower::ServiceExt;

        let root =
            std::env::temp_dir().join(format!("suwayomi-boot-layout-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let config = Arc::new(ServerConfig::open(&root, settings_for(&root)).unwrap());
        let layout = Layout::new(&root, &config);
        layout.create_dirs().unwrap();
        let db = Arc::new(open_database(&root).await.unwrap());
        let conn = db::connect(&db).await.unwrap();
        conn.execute(
            "INSERT INTO manga (id, url, title, initialized, source) VALUES (10, '/m/10', 'Manga Ten', 1, 0)",
            (),
        )
        .await
        .unwrap();
        conn.execute(
            "INSERT INTO chapter (id, url, name, date_upload, chapter_number, manga, source_order, fetched_at, is_downloaded, page_count) VALUES (101, '/c/101', 'Ch 1', 0, 1.0, 10, 1, 0, 0, -1)",
            (),
        )
        .await
        .unwrap();
        let services = Services::build(db, config, layout, Arc::new(SourceRegistry::new()))
            .await
            .unwrap();
        let query = "mutation { fetchChapterPages(input: { clientMutationId: \"t\", chapterId: 101 }) { clientMutationId } }";
        let request = HttpRequest::post("/api/graphql")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "query": query }).to_string(),
            ))
            .unwrap();
        let response = services.api().oneshot(request).await.unwrap();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        assert!(text.contains("Missing source 0"), "{text}");
        let _ = fs::remove_dir_all(&root);
    }
}
