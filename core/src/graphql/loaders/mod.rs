use std::sync::Arc;

use async_graphql::Request;
use async_graphql::dataloader::DataLoader;
use turso::Database;

use crate::graphql::auth::UserType as AuthUser;
use crate::source::SourceRegistry;
use crate::track::manager::TrackerManager;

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

#[must_use]
pub fn attach_loaders(request: Request, db: &Arc<Database>, user: &AuthUser) -> Request {
    attach_all_loaders(request, db, user, None, None)
}

#[must_use]
pub fn attach_all_loaders(
    request: Request,
    db: &Arc<Database>,
    user: &AuthUser,
    sources: Option<Arc<SourceRegistry>>,
    trackers: Option<Arc<TrackerManager>>,
) -> Request {
    let request = attach_global_loaders(request, db, user, sources, trackers.clone());
    if let Ok(user_id) = user.require_user() {
        attach_user_loaders(request, db, user_id, trackers)
    } else {
        request
    }
}

fn attach_global_loaders(
    mut request: Request,
    db: &Arc<Database>,
    user: &AuthUser,
    sources: Option<Arc<SourceRegistry>>,
    trackers: Option<Arc<TrackerManager>>,
) -> Request {
    request = request
        .data(DataLoader::new(
            ExtensionDataLoader::new(Arc::clone(db)),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            ExtensionForSourceDataLoader::new(Arc::clone(db)),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            ExtensionStoreDataLoader::new(Arc::clone(db)),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            ExtensionsForExtensionStore::new(Arc::clone(db)),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            ExtensionCountForExtensionStore::new(Arc::clone(db)),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            SourceDataLoader::new(Arc::clone(db), sources.clone()),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            SourcesForExtensionDataLoader::new(Arc::clone(db), sources.clone()),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            ChapterCountForMangaDataLoader::new(Arc::clone(db)),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            HasDuplicateChaptersForMangaDataLoader::new(Arc::clone(db)),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            MangaCountForSourceDataLoader::new(Arc::clone(db)),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            TrackerStatusesDataLoader::new(trackers),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            UserDataLoader::new(Arc::clone(db), user.clone()),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            PermissionsForUserDataLoader::new(Arc::clone(db), user.clone()),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            RolesForUserDataLoader::new(Arc::clone(db), user.clone()),
            tokio::spawn,
        ));

    if let Some(sources) = sources {
        request = request.data(sources);
    }
    request
}

fn attach_user_loaders(
    request: Request,
    db: &Arc<Database>,
    user_id: i32,
    trackers: Option<Arc<TrackerManager>>,
) -> Request {
    let request = request
        .data(DataLoader::new(
            CategoryDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            CategoriesForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            CategoryCountForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            ChapterDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            ChaptersForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            ChapterFlagCountForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            LastReadChapterForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            LatestReadChapterForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            LatestFetchedChapterForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            LatestUploadedChapterForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            FirstUnreadChapterForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            HighestNumberedChapterForMangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            MangaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            MangaForCategoryDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            MangaCountForCategoryDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            MangaForSourceDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ));
    attach_user_meta_and_track_loaders(request, db, user_id, trackers)
}

fn attach_user_meta_and_track_loaders(
    request: Request,
    db: &Arc<Database>,
    user_id: i32,
    trackers: Option<Arc<TrackerManager>>,
) -> Request {
    request
        .data(DataLoader::new(
            GlobalMetaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            ChapterMetaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            MangaMetaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            CategoryMetaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            SourceMetaDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            TrackerDataLoader::new(trackers.clone(), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            TrackerScoresDataLoader::new(trackers.clone(), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            TrackerTokenExpiredDataLoader::new(trackers.clone(), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            TrackRecordsForMangaIdDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            TrackRecordCountForMangaIdDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            DisplayScoreForTrackRecordDataLoader::new(Arc::clone(db), trackers.clone(), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            DisplayScoreForTrackSearchDataLoader::new(Arc::clone(db), trackers, user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            TrackRecordsForTrackerIdDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            TrackRecordCountForTrackerIdDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
        .data(DataLoader::new(
            TrackRecordDataLoader::new(Arc::clone(db), user_id),
            tokio::spawn,
        ))
}
