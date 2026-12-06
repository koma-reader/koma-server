use std::collections::BTreeMap;

use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};
use turso::Value as SqlValue;

use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::SqlFragment;
use crate::graphql::types::meta_type::{GlobalMetaType, MetaInput};
use crate::user::meta::{modify_meta, modify_metas};

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "GlobalMetaTypeInput")]
pub struct GlobalMetaTypeInput {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct SetGlobalMetaInput {
    pub client_mutation_id: Option<String>,
    pub meta: GlobalMetaTypeInput,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SetGlobalMetaPayload {
    pub client_mutation_id: Option<String>,
    pub meta: GlobalMetaType,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct DeleteGlobalMetaInput {
    pub client_mutation_id: Option<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct DeleteGlobalMetaPayload {
    pub client_mutation_id: Option<String>,
    pub meta: Option<GlobalMetaType>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct SetGlobalMetasInput {
    pub client_mutation_id: Option<String>,
    pub metas: Vec<MetaInput>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SetGlobalMetasPayload {
    pub client_mutation_id: Option<String>,
    pub metas: Vec<GlobalMetaType>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct DeleteGlobalMetasInput {
    pub client_mutation_id: Option<String>,
    pub keys: Option<Vec<String>>,
    pub prefixes: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct DeleteGlobalMetasPayload {
    pub client_mutation_id: Option<String>,
    pub metas: Vec<GlobalMetaType>,
}

#[derive(Default)]
pub struct MetaMutationOps;

#[Object]
impl MetaMutationOps {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn set_global_meta(
        &self,
        ctx: &Context<'_>,
        input: SetGlobalMetaInput,
    ) -> Result<Option<SetGlobalMetaPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let user_id = require_user_id(ctx)?;
                let conn = db_connection(ctx).await?;
                modify_meta(
                    &conn,
                    i64::from(user_id),
                    &input.meta.key,
                    &input.meta.value,
                )
                .await
                .map_err(|err| Error::new(format!("Failed to set global meta: {err}")))?;
                Ok(Some(SetGlobalMetaPayload {
                    client_mutation_id: input.client_mutation_id,
                    meta: GlobalMetaType {
                        key: input.meta.key,
                        value: input.meta.value,
                    },
                }))
            }
            .await,
        )
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn delete_global_meta(
        &self,
        ctx: &Context<'_>,
        input: DeleteGlobalMetaInput,
    ) -> Result<Option<DeleteGlobalMetaPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let user_id = require_user_id(ctx)?;
                let conn = db_connection(ctx).await?;

                let mut rows = conn
                    .query(
                        "SELECT meta_key, value FROM globalmeta WHERE meta_key = ? AND user_id = ?",
                        (input.key.as_str(), i64::from(user_id)),
                    )
                    .await
                    .map_err(|err| Error::new(format!("Failed to query global meta: {err}")))?;
                let meta = match rows
                    .next()
                    .await
                    .map_err(|err| Error::new(format!("Failed to read global meta: {err}")))?
                {
                    Some(row) => Some(GlobalMetaType::from_row(&row).map_err(Error::from)?),
                    None => None,
                };

                conn.execute(
                    "DELETE FROM globalmeta WHERE meta_key = ? AND user_id = ?",
                    (input.key.as_str(), i64::from(user_id)),
                )
                .await
                .map_err(|err| Error::new(format!("Failed to delete global meta: {err}")))?;

                Ok(Some(DeleteGlobalMetaPayload {
                    client_mutation_id: input.client_mutation_id,
                    meta,
                }))
            }
            .await,
        )
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn set_global_metas(
        &self,
        ctx: &Context<'_>,
        input: SetGlobalMetasInput,
    ) -> Result<Option<SetGlobalMetasPayload>> {
        crate::graphql::errors::nullable_field(ctx, async {
            let user_id = require_user_id(ctx)?;
            let conn = db_connection(ctx).await?;

            let mut meta_map = BTreeMap::new();
            for item in input.metas {
                meta_map.insert(item.key, item.value);
            }

            modify_metas(&conn, i64::from(user_id), &meta_map)
                .await
                .map_err(|err| Error::new(format!("Failed to set global metas: {err}")))?;

            let mut updated_metas = Vec::new();
            if !meta_map.is_empty() {
                let keys: Vec<String> = meta_map.into_keys().collect();
                let placeholders = vec!["?"; keys.len()].join(", ");
                let sql = format!(
                    "SELECT meta_key, value FROM globalmeta WHERE user_id = ? AND meta_key IN ({placeholders})"
                );
                let mut params = Vec::with_capacity(1 + keys.len());
                params.push(SqlValue::Integer(i64::from(user_id)));
                params.extend(keys.into_iter().map(SqlValue::Text));
                let mut rows = conn
                    .query(&sql, params)
                    .await
                    .map_err(|err| Error::new(format!("Failed to query global metas: {err}")))?;
                while let Some(row) = rows
                    .next()
                    .await
                    .map_err(|err| Error::new(format!("Failed to read global meta row: {err}")))?
                {
                    updated_metas.push(GlobalMetaType::from_row(&row).map_err(Error::from)?);
                }
            }

            Ok(Some(SetGlobalMetasPayload {
                client_mutation_id: input.client_mutation_id,
                metas: updated_metas,
            }))
        }.await)
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn delete_global_metas(
        &self,
        ctx: &Context<'_>,
        input: DeleteGlobalMetasInput,
    ) -> Result<Option<DeleteGlobalMetasPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let user_id = require_user_id(ctx)?;
                let has_keys = input.keys.as_ref().is_some_and(|k| !k.is_empty());
                let has_prefixes = input.prefixes.as_ref().is_some_and(|p| !p.is_empty());
                if !has_keys && !has_prefixes {
                    return Err(Error::new("Either 'keys' or 'prefixes' must be provided"));
                }

                let key_cond = input.keys.as_deref().filter(|k| !k.is_empty()).map(|k| {
                    let placeholders = vec!["?"; k.len()].join(", ");
                    SqlFragment::new(
                        format!("meta_key IN ({placeholders})"),
                        k.iter().cloned().map(SqlValue::Text).collect(),
                    )
                });
                let prefix_cond = input.prefixes.as_deref().and_then(|p| {
                    let frags: Vec<SqlFragment> = p
                        .iter()
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            SqlFragment::new(
                                "meta_key LIKE ?",
                                vec![SqlValue::Text(format!("{s}%"))],
                            )
                        })
                        .collect();
                    SqlFragment::or_all(frags)
                });
                let meta_key_cond = match (key_cond, prefix_cond) {
                    (Some(k), Some(p)) => k.or(p),
                    (Some(k), None) => k,
                    (None, Some(p)) => p,
                    (None, None) => {
                        return Err(Error::new("Either 'keys' or 'prefixes' must be provided"));
                    }
                };

                let where_frag =
                    SqlFragment::new("user_id = ?", vec![SqlValue::Integer(i64::from(user_id))])
                        .and(meta_key_cond);

                let conn = db_connection(ctx).await?;
                let select_sql = format!(
                    "SELECT meta_key, value FROM globalmeta WHERE {}",
                    where_frag.sql
                );
                let mut rows = conn
                    .query(&select_sql, where_frag.params.clone())
                    .await
                    .map_err(|err| Error::new(format!("Failed to query global metas: {err}")))?;
                let mut metas = Vec::new();
                while let Some(row) = rows
                    .next()
                    .await
                    .map_err(|err| Error::new(format!("Failed to read global meta row: {err}")))?
                {
                    metas.push(GlobalMetaType::from_row(&row).map_err(Error::from)?);
                }

                let delete_sql = format!("DELETE FROM globalmeta WHERE {}", where_frag.sql);
                conn.execute(&delete_sql, where_frag.params)
                    .await
                    .map_err(|err| Error::new(format!("Failed to delete global metas: {err}")))?;

                Ok(Some(DeleteGlobalMetasPayload {
                    client_mutation_id: input.client_mutation_id,
                    metas,
                }))
            }
            .await,
        )
    }
}
