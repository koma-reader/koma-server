use std::sync::Arc;

use crate::db::{Connection, Database};
use async_trait::async_trait;

use crate::db;
use crate::pages::store;
use crate::pages::thumbnail::{Dirs, ThumbnailRefresh, Thumbnails};
use crate::pages::{Error, LOCAL_SOURCE_ID};
use crate::source::SourceRegistry;
use crate::update::update_manga_and_chapters;

pub struct UpdateThumbnailRefresh {
    db: Arc<Database>,
    registry: Arc<SourceRegistry>,
}

impl UpdateThumbnailRefresh {
    #[must_use]
    pub fn new(db: Arc<Database>, registry: Arc<SourceRegistry>) -> Self {
        Self { db, registry }
    }
}

#[async_trait]
impl ThumbnailRefresh for UpdateThumbnailRefresh {
    async fn refresh_thumbnail_url(&self, manga_id: i64) -> Result<Option<String>, Error> {
        let conn = db::connect(&self.db).await?;
        let id = i32::try_from(manga_id).map_err(|_| Error::Invalid("manga id out of range"))?;
        update_manga_and_chapters(&conn, &self.registry, id, true, false, None)
            .await
            .map_err(|error| Error::Io(error.to_string()))?;
        Ok(store::manga(&conn, manga_id).await?.thumbnail_url)
    }
}

pub async fn handle_manga_thumbnail(
    conn: &Connection,
    thumbnails: &Thumbnails<'_>,
    manga_id: i64,
) -> Result<(), Error> {
    let manga = store::manga(conn, manga_id).await?;
    if manga.source == LOCAL_SOURCE_ID {
        return Ok(());
    }
    if store::in_library(conn, manga_id).await? {
        thumbnails.download(&manga).await?;
    } else {
        let dirs = thumbnails.dirs.clone();
        tokio::task::spawn_blocking(move || {
            crate::pages::thumbnail_file::delete_download(&dirs, manga_id)
        })
        .await
        .map_err(|error| Error::Io(error.to_string()))?;
    }
    Ok(())
}

pub fn handle_manga_thumbnail_in_background(
    db: Arc<Database>,
    registry: Arc<SourceRegistry>,
    dirs: Dirs,
    manga_id: i64,
) {
    tokio::spawn(async move {
        let _ = run_in_background(db, registry, &dirs, manga_id).await;
    });
}

pub fn handle_manga_thumbnail_in_scope(
    scope: &crate::lifecycle::TaskScope,
    db: Arc<Database>,
    registry: Arc<SourceRegistry>,
    dirs: Dirs,
    manga_id: i64,
) {
    let token = scope.token().clone();
    scope.spawn(async move {
        tokio::select! {
            () = token.cancelled() => {}
            _ = run_in_background(db, registry, &dirs, manga_id) => {}
        }
    });
}

async fn run_in_background(
    db: Arc<Database>,
    registry: Arc<SourceRegistry>,
    dirs: &Dirs,
    manga_id: i64,
) -> Result<(), Error> {
    let conn = db::connect(&db).await?;
    let refresher = UpdateThumbnailRefresh::new(db, Arc::clone(&registry));
    let thumbnails = Thumbnails {
        sources: &registry,
        refresher: &refresher,
        dirs,
    };
    let result = handle_manga_thumbnail(&conn, &thumbnails, manga_id).await;
    drop(refresher);
    result
}
