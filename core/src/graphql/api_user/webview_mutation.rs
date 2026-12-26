use std::path::PathBuf;
use std::sync::Arc;

use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};

use suwayomi_source_host::{HostHttp, webview::CdpWebView};

use crate::graphql::auth::UserPermission;
use crate::graphql::directives::{RequireAuth, RequirePermissions, RequirePermissionsDirective};

#[derive(Clone, Debug)]
pub struct CacheDir(pub PathBuf);

#[derive(Clone, Debug, Default, InputObject)]
pub struct ClearCookiesAndCacheInput {
    pub client_mutation_id: Option<String>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct ClearCookiesAndCachePayload {
    pub client_mutation_id: Option<String>,
}

#[derive(Default)]
pub struct WebviewMutationRoot {}

#[Object]
impl WebviewMutationRoot {
    #[graphql(
        guard = "RequireAuth.and(RequirePermissions::new(&[UserPermission::ManageCache]))",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageCache])
    )]
    async fn clear_cookies_and_cache(
        &self,
        ctx: &Context<'_>,
        input: Option<ClearCookiesAndCacheInput>,
    ) -> Result<ClearCookiesAndCachePayload> {
        let cache = ctx
            .data_opt::<Arc<CacheDir>>()
            .map(|cache| cache.0.as_path());
        if let Some(browser) = ctx.data_opt::<Arc<CdpWebView>>() {
            browser.clear_profile_and_cache(cache).await?;
        } else {
            if let Some(http) = ctx.data_opt::<Arc<HostHttp>>() {
                http.clear_cookies()?;
            }
            if let Some(path) = cache
                && path.exists()
            {
                std::fs::remove_dir_all(path).map_err(|err| Error::new(err.to_string()))?;
            }
        }
        Ok(ClearCookiesAndCachePayload {
            client_mutation_id: input.and_then(|value| value.client_mutation_id),
        })
    }
}
