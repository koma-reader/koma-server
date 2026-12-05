use std::sync::Arc;

use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};

use crate::graphql::auth::UserPermission;
use crate::graphql::directives::{RequireAuth, RequirePermissions, RequirePermissionsDirective};
use crate::storage::image_response::clear_images;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageCacheDirs {
    pub thumbnail_downloads_root: String,
    pub temp_thumbnail_cache_root: String,
    pub temp_manga_cache_root: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
pub struct ClearCachedImagesInput {
    pub client_mutation_id: Option<String>,
    pub downloaded_thumbnails: Option<bool>,
    pub cached_thumbnails: Option<bool>,
    pub cached_pages: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ClearCachedImagesPayload {
    pub client_mutation_id: Option<String>,
    pub downloaded_thumbnails: Option<bool>,
    pub cached_thumbnails: Option<bool>,
    pub cached_pages: Option<bool>,
}

#[derive(Default)]
pub struct ImageMutationOps;

#[Object]
impl ImageMutationOps {
    #[graphql(
        guard = "RequireAuth.and(RequirePermissions::new(vec![UserPermission::ManageCache]))",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageCache])
    )]
    async fn clear_cached_images(
        &self,
        ctx: &Context<'_>,
        input: ClearCachedImagesInput,
    ) -> Result<ClearCachedImagesPayload> {
        let dirs = Arc::clone(ctx.data::<Arc<ImageCacheDirs>>()?);
        tokio::task::spawn_blocking(move || ClearCachedImagesPayload {
            client_mutation_id: input.client_mutation_id,
            downloaded_thumbnails: clear_if(
                input.downloaded_thumbnails,
                &dirs.thumbnail_downloads_root,
            ),
            cached_thumbnails: clear_if(input.cached_thumbnails, &dirs.temp_thumbnail_cache_root),
            cached_pages: clear_if(input.cached_pages, &dirs.temp_manga_cache_root),
        })
        .await
        .map_err(|err| Error::new(format!("Failed to clear cached images: {err}")))
    }
}

fn clear_if(requested: Option<bool>, save_dir: &str) -> Option<bool> {
    (requested == Some(true)).then(|| clear_images(save_dir))
}
