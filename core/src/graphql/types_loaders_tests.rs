use std::sync::Arc;

use async_graphql::dataloader::DataLoader;
use async_graphql::{Context, EmptyMutation, EmptySubscription, Object, Request, Result, Schema};
use serde_json::json;

use crate::backup::BackupRestoreState as CoreBackupRestoreState;
use crate::db;
use crate::download::model::{
    DownloadQueueItem, DownloadState as CoreDownloadState, DownloadStatus as CoreDownloadStatus,
    Status as CoreStatus,
};
use crate::graphql::auth::{UserPermission, UserRole, UserType as AuthUser};
use crate::graphql::context::{GraphQLContext, attach_request_data};
use crate::graphql::loaders::category_data_loader::CategoryDataLoader;
use crate::graphql::loaders::chapter_data_loader::ChapterDataLoader;
use crate::graphql::loaders::extension_data_loader::ExtensionDataLoader;
use crate::graphql::loaders::extension_store_data_loader::ExtensionStoreDataLoader;
use crate::graphql::loaders::manga_data_loader::MangaDataLoader;
use crate::graphql::loaders::meta_data_loader::GlobalMetaDataLoader;
use crate::graphql::loaders::source_data_loader::SourceDataLoader;
use crate::graphql::loaders::track_data_loader::{TrackRecordDataLoader, TrackerDataLoader};
use crate::graphql::loaders::user_data_loader::UserDataLoader;
use crate::graphql::loaders::{attach_all_loaders, attach_loaders};
use crate::graphql::long_as_string::LongString;
use crate::graphql::types::{
    AboutWebUI, BackupRestoreStatus, CategoryType, ChapterDownloadReorder, ChapterType,
    DownloadStatus, ExtensionStoreType, ExtensionType, Filter, FilterChange, GlobalMetaType,
    KoSyncStatusPayload, MangaType, MetaInput, PartialBackupFlags, Preference, SourceType,
    StartSyncResult, SyncState, SyncStatus, TrackRecordType, TrackerType, UpdateState,
    UpdateStatus, UpdateStatusCategoryType, UpdateStatusType, UserCodePurpose, UserCodeType,
    UserType, WebUIChannel, WebUIUpdateInfo, WebUIUpdateStatus, filter_of, preference_of,
};
use crate::source::{
    Filter as SourceFilter, Preference as SourcePreference, TriState as SourceTriState,
};
use crate::track::http::HttpClient;
use crate::track::manager::{ANILIST, TrackerManager};
use crate::track::preferences::{MemoryStore, TrackerPreferences};

struct TestQuery;

#[Object]
impl TestQuery {
    async fn category(&self, ctx: &Context<'_>, id: i32) -> Result<Option<CategoryType>> {
        let loader = ctx.data::<DataLoader<CategoryDataLoader>>()?;
        loader
            .load_one(id)
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn manga(&self, ctx: &Context<'_>, id: i32) -> Result<Option<MangaType>> {
        let loader = ctx.data::<DataLoader<MangaDataLoader>>()?;
        loader
            .load_one(id)
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn chapter(&self, ctx: &Context<'_>, id: i32) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<ChapterDataLoader>>()?;
        loader
            .load_one(id)
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn extension(
        &self,
        ctx: &Context<'_>,
        pkg_name: String,
    ) -> Result<Option<ExtensionType>> {
        let loader = ctx.data::<DataLoader<ExtensionDataLoader>>()?;
        loader
            .load_one(pkg_name)
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn extension_store(
        &self,
        ctx: &Context<'_>,
        index_url: String,
    ) -> Result<Option<ExtensionStoreType>> {
        let loader = ctx.data::<DataLoader<ExtensionStoreDataLoader>>()?;
        loader
            .load_one(index_url)
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn source(&self, ctx: &Context<'_>, id: LongString) -> Result<Option<SourceType>> {
        let loader = ctx.data::<DataLoader<SourceDataLoader>>()?;
        loader
            .load_one(id.value())
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn global_meta(&self, ctx: &Context<'_>, key: String) -> Result<Option<GlobalMetaType>> {
        let loader = ctx.data::<DataLoader<GlobalMetaDataLoader>>()?;
        loader
            .load_one(key)
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn user(&self, ctx: &Context<'_>, id: i32) -> Result<Option<UserType>> {
        let loader = ctx.data::<DataLoader<UserDataLoader>>()?;
        loader
            .load_one(id)
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn track_record(&self, ctx: &Context<'_>, id: i32) -> Result<Option<TrackRecordType>> {
        let loader = ctx.data::<DataLoader<TrackRecordDataLoader>>()?;
        loader
            .load_one(id)
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn tracker(&self, ctx: &Context<'_>, id: i32) -> Result<Option<TrackerType>> {
        let loader = ctx.data::<DataLoader<TrackerDataLoader>>()?;
        loader
            .load_one(id)
            .await
            .map_err(|err| async_graphql::Error::new(err.as_ref().clone()))
    }

    async fn backup_status(&self) -> BackupRestoreStatus {
        BackupRestoreStatus::from(&CoreBackupRestoreState::RestoringManga {
            current: 3,
            total_manga: 10,
            title: "Manga".to_string(),
        })
    }

    async fn download_status(&self) -> DownloadStatus {
        let mut item = DownloadQueueItem::new(10, 1, 1, 0, 5);
        item.state = CoreDownloadState::Downloading;
        item.progress = 0.5;
        let core = CoreDownloadStatus {
            status: CoreStatus::Started,
            queue: vec![item],
        };
        DownloadStatus::from(&core)
    }

    async fn update_status(&self) -> UpdateStatus {
        UpdateStatus {
            is_running: true,
            skipped_categories: UpdateStatusCategoryType {
                category_ids: vec![],
            },
            updating_categories: UpdateStatusCategoryType {
                category_ids: vec![0],
            },
            pending_jobs: UpdateStatusType { manga_ids: vec![1] },
            running_jobs: UpdateStatusType { manga_ids: vec![] },
            complete_jobs: UpdateStatusType { manga_ids: vec![] },
            failed_jobs: UpdateStatusType { manga_ids: vec![] },
            skipped_jobs: UpdateStatusType { manga_ids: vec![] },
        }
    }

    async fn sync_status(&self) -> SyncStatus {
        SyncStatus {
            state: SyncState::Success,
            start_date: LongString::new(1_700_000_000),
            end_date: Some(LongString::new(1_700_000_010)),
            backup_restore_id: None,
            error_message: None,
        }
    }

    async fn start_sync_result(&self) -> StartSyncResult {
        StartSyncResult::Success
    }

    async fn ko_sync(&self) -> KoSyncStatusPayload {
        KoSyncStatusPayload {
            is_logged_in: true,
            server_address: Some("https://sync.example.com".to_string()),
            username: Some("reader".to_string()),
        }
    }

    async fn web_ui(&self) -> AboutWebUI {
        AboutWebUI {
            channel: WebUIChannel::Stable,
            tag: "r2500".to_string(),
            update_timestamp: LongString::new(1_700_000_000),
        }
    }

    async fn web_ui_status(&self) -> WebUIUpdateStatus {
        WebUIUpdateStatus {
            info: WebUIUpdateInfo {
                channel: WebUIChannel::Preview,
                tag: "r2501".to_string(),
            },
            state: UpdateState::Downloading,
            progress: 42,
        }
    }

    async fn user_code(&self) -> UserCodeType {
        UserCodeType {
            id: 7,
            purpose: UserCodePurpose::Registration,
            created_at: LongString::new(100),
            expires_at: LongString::new(200),
            permissions: Some(vec![UserPermission::DownloadChapters]),
            user_id: Some(1),
            created_by_id: 1,
        }
    }

    async fn sample_filters(&self) -> Vec<Filter> {
        vec![
            filter_of(&SourceFilter::Header {
                name: "Section".to_string(),
            }),
            filter_of(&SourceFilter::TriState {
                name: "Action".to_string(),
                default: SourceTriState::Include,
            }),
        ]
    }

    async fn sample_prefs(&self) -> Vec<Preference> {
        vec![preference_of(&SourcePreference::SwitchPreference {
            key: Some("k".to_string()),
            title: Some("Title".to_string()),
            summary: None,
            visible: true,
            enabled: true,
            current_value: Some(true),
            default: false,
        })]
    }

    async fn echo_inputs(
        &self,
        flags: PartialBackupFlags,
        meta: MetaInput,
        reorder: ChapterDownloadReorder,
        filter_change: FilterChange,
    ) -> bool {
        let _ = (flags, meta, reorder, filter_change);
        true
    }
}

async fn seed_db() -> Arc<turso::Database> {
    let database = Arc::new(db::open(":memory:").await.unwrap());
    let conn = db::connect(&database).await.unwrap();
    conn.execute(
        "INSERT INTO extensionstore (index_url, name, badge_label, signing_key, contact_website, is_legacy) VALUES ('https://repo.example/index.min.json', 'Main Repo', 'Main', 'key1', 'https://repo.example', 0)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "UPDATE extension SET store_index_url = 'https://repo.example/index.min.json' WHERE id = 1",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO manga (id, url, title, initialized, genre, status, thumbnail_url, source, update_strategy, last_fetched_at, chapters_last_fetched_at) VALUES (1, '/m/1', 'One Piece', 1, 'Action, Adventure', 1, '/thumb.jpg', 0, 'ALWAYS_UPDATE', 1000, 2000)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO mangauser (manga, user_id, in_library, in_library_at) VALUES (1, 1, 1, 500)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO chapter (id, url, name, date_upload, chapter_number, source_order, manga, page_count, fetched_at) VALUES (10, '/c/1', 'Ch 1', 100, 1.0, 1, 1, 12, 1000)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO chapter (id, url, name, date_upload, chapter_number, source_order, manga, page_count, fetched_at) VALUES (11, '/c/2', 'Ch 2', 200, 2.0, 2, 1, 15, 2000)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO chapter (id, url, name, date_upload, chapter_number, source_order, manga, page_count, fetched_at) VALUES (12, '/c/2b', 'Ch 2 dup', 250, 2.0, 3, 1, 16, 2500)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO chapteruser (chapter, user_id, read, bookmark, last_page_read, last_read_at, is_downloaded) VALUES (10, 1, 1, 1, 12, 3000, 1)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO globalmeta (meta_key, value, user_id) VALUES ('theme', 'dark', 1)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO mangameta (meta_key, value, manga_ref, user_id) VALUES ('note', 'great', 1, 1)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO categorymeta (meta_key, value, category_ref, user_id) VALUES ('sort', 'az', 0, 1)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO chaptermeta (meta_key, value, chapter_ref, user_id) VALUES ('k', 'v', 10, 1)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO sourcemeta (meta_key, value, source_ref, user_id) VALUES ('s', 'v', 0, 1)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO trackrecord (id, manga_id, sync_id, remote_id, title, last_chapter_read, total_chapters, status, score, remote_url, start_date, finish_date, private, user_id) VALUES (1, 1, 2, 999, 'One Piece', 1.0, 1000, 1, 9.0, 'https://anilist.co/manga/999', 0, 0, 0, 1)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO userpermissions (user_id, permission) VALUES (1, 'MANAGE_USERS')",
        (),
    )
    .await
    .unwrap();
    database
}

#[tokio::test]
async fn graphql_manga_category_chapter_and_loaders_work_end_to_end() {
    let database = seed_db().await;
    let admin = AuthUser::Admin {
        id: 1,
        roles: vec![UserRole::Admin],
    };
    let schema = Schema::build(TestQuery, EmptyMutation, EmptySubscription).finish();
    let req = attach_request_data(
        Request::new(
            r#"{
                manga(id: 1) {
                    id
                    title
                    sourceId
                    thumbnailUrl
                    genre
                    status
                    updateStrategy
                    inLibrary
                    inLibraryAt
                    unreadCount
                    downloadCount
                    bookmarkCount
                    hasDuplicateChapters
                    lastReadChapter { id name }
                    latestReadChapter { id name }
                    latestFetchedChapter { id name }
                    latestUploadedChapter { id name }
                    firstUnreadChapter { id name }
                    highestNumberedChapter { id name }
                    chapters { totalCount nodes { id name user { isRead isDownloaded } meta { key value } } }
                    meta { key value }
                    source { id name iconUrl meta { key value } extension { pkgName extensionStore { name } } }
                    user { inLibrary unreadCount }
                }
                category(id: 0) {
                    id
                    name
                    default
                    includeInUpdate
                    mangas { totalCount nodes { id title } }
                    meta { key value }
                }
                globalMeta(key: "theme") { key value }
                user(id: 1) { id username roles permissions }
                userCode { id purpose createdBy { username } user { username } }
            }"#,
        ),
        GraphQLContext::new(Arc::clone(&database), admin),
    );
    let resp = schema.execute(req).await;
    assert!(resp.errors.is_empty(), "errors: {:?}", resp.errors);
    let data = resp.data.into_json().unwrap();
    assert_eq!(data["manga"]["title"], json!("One Piece"));
    assert_eq!(data["manga"]["sourceId"], json!("0"));
    assert_eq!(
        data["manga"]["thumbnailUrl"],
        json!("/api/v1/manga/1/thumbnail")
    );
    assert_eq!(data["manga"]["genre"], json!(["Action", "Adventure"]));
    assert_eq!(data["manga"]["status"], json!("ONGOING"));
    assert_eq!(data["manga"]["unreadCount"], json!(2));
    assert_eq!(data["manga"]["downloadCount"], json!(1));
    assert_eq!(data["manga"]["bookmarkCount"], json!(1));
    assert_eq!(data["manga"]["hasDuplicateChapters"], json!(true));
    assert_eq!(data["manga"]["lastReadChapter"]["id"], json!(10));
    assert_eq!(data["manga"]["latestReadChapter"]["id"], json!(10));
    assert_eq!(data["manga"]["latestFetchedChapter"]["id"], json!(12));
    assert_eq!(data["manga"]["latestUploadedChapter"]["id"], json!(12));
    assert_eq!(data["manga"]["firstUnreadChapter"]["id"], json!(11));
    assert_eq!(data["manga"]["highestNumberedChapter"]["id"], json!(12));
    assert_eq!(data["manga"]["chapters"]["totalCount"], json!(3));
    assert_eq!(
        data["manga"]["source"]["extension"]["extensionStore"]["name"],
        json!("Main Repo")
    );
    assert_eq!(data["category"]["mangas"]["totalCount"], json!(1));
    assert_eq!(data["globalMeta"]["value"], json!("dark"));
    assert_eq!(data["user"]["roles"], json!(["ADMIN"]));
    assert_eq!(data["user"]["permissions"], json!(["MANAGE_USERS"]));
    assert_eq!(data["userCode"]["createdBy"]["username"], json!("admin"));
}

#[tokio::test]
async fn graphql_total_count_fast_path_and_trackers_and_status_types() {
    let database = seed_db().await;
    let admin = AuthUser::Admin {
        id: 1,
        roles: vec![UserRole::Admin],
    };
    let trackers = Arc::new(TrackerManager::new(
        HttpClient::new(),
        TrackerPreferences::new(Arc::new(MemoryStore::default())),
    ));
    let schema = Schema::build(TestQuery, EmptyMutation, EmptySubscription).finish();
    let req = attach_all_loaders(
        Request::new(
            r#"{
                manga(id: 1) {
                    chapters { totalCount }
                    trackRecords { totalCount }
                }
                category(id: 0) {
                    mangas { totalCount }
                }
                extensionStore(indexUrl: "https://repo.example/index.min.json") {
                    name
                    extensions { totalCount }
                }
                tracker(id: 2) {
                    id
                    name
                    icon
                    isLoggedIn
                    supportsTrackDeletion
                    statuses { value name }
                    trackRecords { totalCount }
                }
                trackRecord(id: 1) {
                    id
                    remoteId
                    tracker { name }
                    manga { title }
                }
                backupStatus { state totalManga mangaProgress }
                downloadStatus { state queue { state progress chapter { name } manga { title } } }
                updateStatus { isRunning updatingCategories { categories { totalCount } } pendingJobs { mangas { totalCount } } }
                syncStatus { state startDate endDate }
                koSync { isLoggedIn username }
                webUi { channel tag updateTimestamp }
                webUiStatus { state progress info { channel tag } }
                sampleFilters { __typename ... on HeaderFilter { name } ... on TriStateFilter { name default } }
                samplePrefs { __typename ... on SwitchPreference { key currentValue default } }
            }"#,
        ),
        &database,
        &admin,
        None,
        Some(trackers),
    );
    let resp = schema.execute(req).await;
    assert!(resp.errors.is_empty(), "errors: {:?}", resp.errors);
    let data = resp.data.into_json().unwrap();
    assert_eq!(data["manga"]["chapters"]["totalCount"], json!(3));
    assert_eq!(data["manga"]["trackRecords"]["totalCount"], json!(1));
    assert_eq!(data["category"]["mangas"]["totalCount"], json!(1));
    assert_eq!(data["extensionStore"]["extensions"]["totalCount"], json!(1));
    assert_eq!(data["tracker"]["id"], json!(ANILIST));
    assert_eq!(data["tracker"]["trackRecords"]["totalCount"], json!(1));
    assert_eq!(data["trackRecord"]["remoteId"], json!("999"));
    assert_eq!(data["backupStatus"]["state"], json!("RESTORING_MANGA"));
    assert_eq!(data["downloadStatus"]["state"], json!("STARTED"));
    assert_eq!(
        data["downloadStatus"]["queue"][0]["chapter"]["name"],
        json!("Ch 1")
    );
    assert_eq!(
        data["updateStatus"]["pendingJobs"]["mangas"]["totalCount"],
        json!(1)
    );
    assert_eq!(data["syncStatus"]["state"], json!("SUCCESS"));
    assert_eq!(data["koSync"]["username"], json!("reader"));
    assert_eq!(data["webUi"]["channel"], json!("STABLE"));
    assert_eq!(data["webUiStatus"]["progress"], json!(42));
}

#[tokio::test]
async fn user_loader_denies_cross_user_access_without_manage_users() {
    let database = seed_db().await;
    let regular = AuthUser::User {
        id: 2,
        permissions: vec![],
        roles: vec![UserRole::User],
    };
    let schema = Schema::build(TestQuery, EmptyMutation, EmptySubscription).finish();
    let req = attach_loaders(
        Request::new("{ user(id: 1) { id username } }"),
        &database,
        &regular,
    );
    let resp = schema.execute(req).await;
    assert_eq!(resp.errors.len(), 1);
    assert_eq!(resp.errors[0].message, "Forbidden");
}
