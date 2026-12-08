use std::sync::{Arc, OnceLock};

use async_graphql::dataloader::DataLoader;
use async_graphql::{Context, Request, Result};
use tokio::sync::{Mutex, MutexGuard, OnceCell};
use turso::{Connection, Database};

use crate::db;
use crate::graphql::context::CategoryByIdLoader;

use crate::graphql::auth::UserType as AuthUser;
use crate::source::SourceRegistry;
use crate::track::manager::Trackers;

pub mod category_data_loader;
pub mod chapter_data_loader;
pub mod extension_data_loader;
pub mod extension_store_data_loader;
pub mod manga_data_loader;
pub mod meta_data_loader;
pub mod source_data_loader;
pub mod track_data_loader;
pub mod user_data_loader;

pub use category_data_loader::{
    CategoriesForMangaDataLoader, CategoryCountForMangaDataLoader, CategoryDataLoader,
};
pub use chapter_data_loader::{
    ChapterCountForMangaDataLoader, ChapterDataLoader, ChapterFlagCountForMangaDataLoader,
    ChaptersForMangaDataLoader, FirstUnreadChapterForMangaDataLoader,
    HasDuplicateChaptersForMangaDataLoader, HighestNumberedChapterForMangaDataLoader,
    LastReadChapterForMangaDataLoader, LatestFetchedChapterForMangaDataLoader,
    LatestReadChapterForMangaDataLoader, LatestUploadedChapterForMangaDataLoader,
    MangaChapterStats,
};
pub use extension_data_loader::{ExtensionDataLoader, ExtensionForSourceDataLoader};
pub use extension_store_data_loader::{
    ExtensionCountForExtensionStore, ExtensionStoreDataLoader, ExtensionsForExtensionStore,
};
pub use manga_data_loader::{
    MangaCountForCategoryDataLoader, MangaCountForSourceDataLoader, MangaDataLoader,
    MangaForCategoryDataLoader, MangaForSourceDataLoader,
};
pub use meta_data_loader::{
    CategoryMetaDataLoader, ChapterMetaDataLoader, GlobalMetaDataLoader, MangaMetaDataLoader,
    SourceMetaDataLoader,
};
pub use source_data_loader::{SourceDataLoader, SourcesForExtensionDataLoader};
pub use track_data_loader::{
    DisplayScoreForTrackRecordDataLoader, DisplayScoreForTrackSearchDataLoader,
    TrackRecordCountForMangaIdDataLoader, TrackRecordCountForTrackerIdDataLoader,
    TrackRecordDataLoader, TrackRecordsForMangaIdDataLoader, TrackRecordsForTrackerIdDataLoader,
    TrackerDataLoader, TrackerScoresDataLoader, TrackerStatusesDataLoader,
    TrackerTokenExpiredDataLoader,
};
pub use user_data_loader::{PermissionsForUserDataLoader, RolesForUserDataLoader, UserDataLoader};

#[derive(Clone)]
pub struct LoaderDb {
    db: Arc<Database>,
    connection: Arc<OnceCell<Mutex<Connection>>>,
}

impl From<Arc<Database>> for LoaderDb {
    fn from(db: Arc<Database>) -> Self {
        Self {
            db,
            connection: Arc::default(),
        }
    }
}

impl LoaderDb {
    pub(super) async fn connection(&self) -> turso::Result<MutexGuard<'_, Connection>> {
        let connection = self
            .connection
            .get_or_try_init(|| async { db::connect(&self.db).await.map(Mutex::new) })
            .await?;
        Ok(connection.lock().await)
    }
}

pub(crate) trait RequestLoader: Send + Sync + Sized + 'static {
    fn from_request(loaders: &RequestLoaders) -> Option<&DataLoader<Self>>;
}

pub(crate) fn loader<'a, T: RequestLoader>(ctx: &Context<'a>) -> Result<&'a DataLoader<T>> {
    ctx.data_opt::<DataLoader<T>>()
        .or_else(|| ctx.data_opt::<RequestLoaders>().and_then(T::from_request))
        .map_or_else(|| loader::<T>(ctx), Ok)
}

macro_rules! request_loaders {
    ($($field:ident: $ty:ident = |$request:ident| $init:expr),* $(,)?) => {
        pub(crate) struct RequestLoaders {
            db: LoaderDb,
            user: AuthUser,
            user_id: Option<i32>,
            sources: Option<Arc<SourceRegistry>>,
            trackers: Option<Arc<Trackers>>,
            $($field: OnceLock<Option<DataLoader<$ty>>>,)*
        }

        impl RequestLoaders {
            fn new(db: LoaderDb, user: AuthUser, sources: Option<Arc<SourceRegistry>>, trackers: Option<Arc<Trackers>>) -> Self {
                Self { db, user_id: user.require_user().ok(), user, sources, trackers, $($field: OnceLock::new(),)* }
            }
        }

        $(impl RequestLoader for $ty {
            fn from_request($request: &RequestLoaders) -> Option<&DataLoader<Self>> {
                $request.$field.get_or_init(|| {
                    $init.map(|loader| DataLoader::new(loader, tokio::spawn))
                }).as_ref()
            }
        })*
    };
}

request_loaders! {
    extension: ExtensionDataLoader = |r| Some(ExtensionDataLoader::new(r.db.clone())),
    extension_for_source: ExtensionForSourceDataLoader = |r| Some(ExtensionForSourceDataLoader::new(r.db.clone())),
    extension_store: ExtensionStoreDataLoader = |r| Some(ExtensionStoreDataLoader::new(r.db.clone())),
    extensions_for_extension_store: ExtensionsForExtensionStore = |r| Some(ExtensionsForExtensionStore::new(r.db.clone())),
    extension_count_for_extension_store: ExtensionCountForExtensionStore = |r| Some(ExtensionCountForExtensionStore::new(r.db.clone())),
    source: SourceDataLoader = |r| Some(SourceDataLoader::new(r.db.clone(), r.sources.clone())),
    sources_for_extension: SourcesForExtensionDataLoader = |r| Some(SourcesForExtensionDataLoader::new(r.db.clone(), r.sources.clone())),
    chapter_count_for_manga: ChapterCountForMangaDataLoader = |r| Some(ChapterCountForMangaDataLoader::new(r.db.clone())),
    has_duplicate_chapters_for_manga: HasDuplicateChaptersForMangaDataLoader = |r| Some(HasDuplicateChaptersForMangaDataLoader::new(r.db.clone())),
    manga_count_for_source: MangaCountForSourceDataLoader = |r| Some(MangaCountForSourceDataLoader::new(r.db.clone())),
    tracker_statuses: TrackerStatusesDataLoader = |r| Some(TrackerStatusesDataLoader::new(r.trackers.clone())),
    user_by_id: UserDataLoader = |r| Some(UserDataLoader::new(r.db.clone(), r.user.clone())),
    permissions_for_user: PermissionsForUserDataLoader = |r| Some(PermissionsForUserDataLoader::new(r.db.clone(), r.user.clone())),
    roles_for_user: RolesForUserDataLoader = |r| Some(RolesForUserDataLoader::new(r.db.clone(), r.user.clone())),
    category: CategoryDataLoader = |r| Some(CategoryDataLoader::new(r.db.clone(), r.user_id?)),
    categories_for_manga: CategoriesForMangaDataLoader = |r| Some(CategoriesForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    category_count_for_manga: CategoryCountForMangaDataLoader = |r| Some(CategoryCountForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    chapter: ChapterDataLoader = |r| Some(ChapterDataLoader::new(r.db.clone(), r.user_id?)),
    chapters_for_manga: ChaptersForMangaDataLoader = |r| Some(ChaptersForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    chapter_flag_count_for_manga: ChapterFlagCountForMangaDataLoader = |r| Some(ChapterFlagCountForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    last_read_chapter_for_manga: LastReadChapterForMangaDataLoader = |r| Some(LastReadChapterForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    latest_read_chapter_for_manga: LatestReadChapterForMangaDataLoader = |r| Some(LatestReadChapterForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    latest_fetched_chapter_for_manga: LatestFetchedChapterForMangaDataLoader = |r| Some(LatestFetchedChapterForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    latest_uploaded_chapter_for_manga: LatestUploadedChapterForMangaDataLoader = |r| Some(LatestUploadedChapterForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    first_unread_chapter_for_manga: FirstUnreadChapterForMangaDataLoader = |r| Some(FirstUnreadChapterForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    highest_numbered_chapter_for_manga: HighestNumberedChapterForMangaDataLoader = |r| Some(HighestNumberedChapterForMangaDataLoader::new(r.db.clone(), r.user_id?)),
    manga: MangaDataLoader = |r| Some(MangaDataLoader::new(r.db.clone(), r.user_id?)),
    manga_for_category: MangaForCategoryDataLoader = |r| Some(MangaForCategoryDataLoader::new(r.db.clone(), r.user_id?)),
    manga_count_for_category: MangaCountForCategoryDataLoader = |r| Some(MangaCountForCategoryDataLoader::new(r.db.clone(), r.user_id?)),
    manga_for_source: MangaForSourceDataLoader = |r| Some(MangaForSourceDataLoader::new(r.db.clone(), r.user_id?)),
    global_meta: GlobalMetaDataLoader = |r| Some(GlobalMetaDataLoader::new(r.db.clone(), r.user_id?)),
    chapter_meta: ChapterMetaDataLoader = |r| Some(ChapterMetaDataLoader::new(r.db.clone(), r.user_id?)),
    manga_meta: MangaMetaDataLoader = |r| Some(MangaMetaDataLoader::new(r.db.clone(), r.user_id?)),
    category_meta: CategoryMetaDataLoader = |r| Some(CategoryMetaDataLoader::new(r.db.clone(), r.user_id?)),
    source_meta: SourceMetaDataLoader = |r| Some(SourceMetaDataLoader::new(r.db.clone(), r.user_id?)),
    tracker: TrackerDataLoader = |r| Some(TrackerDataLoader::new(r.trackers.clone(), r.user_id?)),
    tracker_scores: TrackerScoresDataLoader = |r| Some(TrackerScoresDataLoader::new(r.trackers.clone(), r.user_id?)),
    tracker_token_expired: TrackerTokenExpiredDataLoader = |r| Some(TrackerTokenExpiredDataLoader::new(r.trackers.clone(), r.user_id?)),
    track_records_for_manga_id: TrackRecordsForMangaIdDataLoader = |r| Some(TrackRecordsForMangaIdDataLoader::new(r.db.clone(), r.user_id?)),
    track_record_count_for_manga_id: TrackRecordCountForMangaIdDataLoader = |r| Some(TrackRecordCountForMangaIdDataLoader::new(r.db.clone(), r.user_id?)),
    display_score_for_track_record: DisplayScoreForTrackRecordDataLoader = |r| Some(DisplayScoreForTrackRecordDataLoader::new(r.db.clone(), r.trackers.clone(), r.user_id?)),
    display_score_for_track_search: DisplayScoreForTrackSearchDataLoader = |r| Some(DisplayScoreForTrackSearchDataLoader::new(r.db.clone(), r.trackers.clone(), r.user_id?)),
    track_records_for_tracker_id: TrackRecordsForTrackerIdDataLoader = |r| Some(TrackRecordsForTrackerIdDataLoader::new(r.db.clone(), r.user_id?)),
    track_record_count_for_tracker_id: TrackRecordCountForTrackerIdDataLoader = |r| Some(TrackRecordCountForTrackerIdDataLoader::new(r.db.clone(), r.user_id?)),
    track_record: TrackRecordDataLoader = |r| Some(TrackRecordDataLoader::new(r.db.clone(), r.user_id?)),
    category_by_id_loader: CategoryByIdLoader = |r| Some(CategoryByIdLoader::new(r.db.clone(), r.user_id?)),
}

#[must_use]
pub fn attach_loaders(request: Request, db: &Arc<Database>, user: &AuthUser) -> Request {
    attach_all_loaders(request, db, user, None, None)
}

#[must_use]
pub fn attach_all_loaders(
    mut request: Request,
    db: &Arc<Database>,
    user: &AuthUser,
    sources: Option<Arc<SourceRegistry>>,
    trackers: Option<Arc<Trackers>>,
) -> Request {
    if let Some(sources) = &sources {
        request = request.data(Arc::clone(sources));
    }
    request.data(RequestLoaders::new(
        Arc::clone(db).into(),
        user.clone(),
        sources,
        trackers,
    ))
}

macro_rules! load_in_batches {
    ($all_keys:expr, |$keys:ident| $batch:expr) => {{
        let all_keys = $all_keys;
        let mut values = std::collections::HashMap::new();
        for $keys in all_keys.chunks($crate::graphql::in_ids::MAX_IN_BATCH) {
            let batch: std::result::Result<_, std::sync::Arc<String>> = $batch.await;
            let batch = batch?;
            if all_keys.len() <= $crate::graphql::in_ids::MAX_IN_BATCH {
                values = batch;
            } else {
                values.extend(batch);
            }
        }
        Ok(values)
    }};
}

pub(super) use load_in_batches;
