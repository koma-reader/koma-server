use std::sync::Arc;

use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};

use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::directives::RequireAuth;
use crate::graphql::types::update_type::{LibraryUpdateStatus, UpdateStatus};
use crate::library::get_category_list;
use crate::update::Updater;

#[derive(Default)]
pub struct UpdateMutation;

#[derive(Clone, Debug, InputObject)]
pub struct UpdateLibraryInput {
    pub client_mutation_id: Option<String>,
    pub categories: Option<Vec<i32>>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateLibraryPayload {
    pub client_mutation_id: Option<String>,
    pub update_status: LibraryUpdateStatus,
}

#[derive(Clone, Debug, Default, InputObject)]
pub struct UpdateLibraryMangaInput {
    pub client_mutation_id: Option<String>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateLibraryMangaPayload {
    pub client_mutation_id: Option<String>,
    pub update_status: UpdateStatus,
}

#[derive(Clone, Debug, InputObject)]
pub struct UpdateCategoryMangaInput {
    pub client_mutation_id: Option<String>,
    pub categories: Vec<i32>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateCategoryMangaPayload {
    pub client_mutation_id: Option<String>,
    pub update_status: UpdateStatus,
}

#[derive(Clone, Debug, Default, InputObject)]
pub struct UpdateStopInput {
    pub client_mutation_id: Option<String>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateStopPayload {
    pub client_mutation_id: Option<String>,
}

async fn queue_categories(
    ctx: &Context<'_>,
    updater: &Updater,
    user_id: i32,
    categories_filter: Option<&[i32]>,
) -> Result<()> {
    let conn = db_connection(ctx).await?;
    let all_categories = get_category_list(&conn, user_id, true)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let filtered = all_categories
        .into_iter()
        .filter(|cat| categories_filter.is_none_or(|ids| ids.contains(&cat.id)))
        .collect();
    let force_all = categories_filter.is_some_and(|ids| !ids.is_empty());
    updater
        .add_categories_to_update_queue(user_id, filtered, Some(true), force_all, false)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    Ok(())
}

#[Object]
impl UpdateMutation {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn update_library(
        &self,
        ctx: &Context<'_>,
        input: UpdateLibraryInput,
    ) -> Result<Option<UpdateLibraryPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let user_id = require_user_id(ctx)?;
                let updater = ctx.data::<Arc<Updater>>()?;
                queue_categories(ctx, updater, user_id, input.categories.as_deref()).await?;
                Ok(Some(UpdateLibraryPayload {
                    client_mutation_id: input.client_mutation_id,
                    update_status: LibraryUpdateStatus::from(&updater.get_status()),
                }))
            }
            .await,
        )
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn update_library_manga(
        &self,
        ctx: &Context<'_>,
        input: UpdateLibraryMangaInput,
    ) -> Result<Option<UpdateLibraryMangaPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let user_id = require_user_id(ctx)?;
                let updater = ctx.data::<Arc<Updater>>()?;
                queue_categories(ctx, updater, user_id, None).await?;
                Ok(Some(UpdateLibraryMangaPayload {
                    client_mutation_id: input.client_mutation_id,
                    update_status: UpdateStatus::from(&updater.get_status_deprecated()),
                }))
            }
            .await,
        )
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn update_category_manga(
        &self,
        ctx: &Context<'_>,
        input: UpdateCategoryMangaInput,
    ) -> Result<Option<UpdateCategoryMangaPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let user_id = require_user_id(ctx)?;
                let updater = ctx.data::<Arc<Updater>>()?;
                queue_categories(ctx, updater, user_id, Some(&input.categories)).await?;
                Ok(Some(UpdateCategoryMangaPayload {
                    client_mutation_id: input.client_mutation_id,
                    update_status: UpdateStatus::from(&updater.get_status_deprecated()),
                }))
            }
            .await,
        )
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn update_stop(
        &self,
        ctx: &Context<'_>,
        input: UpdateStopInput,
    ) -> Result<UpdateStopPayload> {
        std::future::ready(()).await;
        let updater = ctx.data::<Arc<Updater>>()?;
        updater.reset();
        Ok(UpdateStopPayload {
            client_mutation_id: input.client_mutation_id,
        })
    }
}
