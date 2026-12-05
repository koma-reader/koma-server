use std::sync::Arc;

use async_graphql::{Context, Object, Result};

use crate::download::DownloadManager;
use crate::graphql::directives::RequireAuth;
use crate::graphql::types::download_type::DownloadStatus;

#[derive(Default)]
pub struct DownloadQuery;

#[Object]
impl DownloadQuery {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn download_status(&self, ctx: &Context<'_>) -> Result<DownloadStatus> {
        std::future::ready(()).await;
        let manager = ctx.data::<Arc<DownloadManager>>()?;
        Ok(DownloadStatus::from(&manager.get_status()))
    }
}
