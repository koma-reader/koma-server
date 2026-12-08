use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};
use turso::Value as SqlValue;

use crate::graphql::auth::UserPermission;
use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::directives::{RequireAuth, RequirePermissions, RequirePermissionsDirective};
use crate::graphql::in_ids::{in_i32_ids, in_i64_ids};
use crate::graphql::long_as_string::LongString;
use crate::graphql::types::manga_type::MangaType;
use crate::graphql::types::meta_type::{MetaInput, SourceMetaType};
use crate::graphql::types::row_helpers::row_i64;
use crate::graphql::types::source_type::{
    FilterChange, Preference, SourceType, TriState, preference_of,
};
use crate::manga::{insert_or_update, modify_source_meta, modify_source_metas};
use crate::source::{
    Filter as CoreFilter, FilterChange as CoreFilterChange, PrefValue,
    Preference as CorePreference, SortSelection as CoreSortSelection, SourceRegistry,
    TriState as CoreTriState,
};

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "SourceMetaTypeInput")]
pub struct SourceMetaTypeInput {
    pub key: String,
    pub value: String,
    pub source_id: LongString,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct SetSourceMetaInput {
    pub client_mutation_id: Option<String>,
    pub meta: SourceMetaTypeInput,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SetSourceMetaPayload {
    pub client_mutation_id: Option<String>,
    pub meta: SourceMetaType,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct DeleteSourceMetaInput {
    pub client_mutation_id: Option<String>,
    pub source_id: LongString,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct DeleteSourceMetaPayload {
    pub client_mutation_id: Option<String>,
    pub meta: Option<SourceMetaType>,
    pub source: Option<SourceType>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "SetSourceMetasItemInput")]
pub struct SetSourceMetasItem {
    pub source_ids: Vec<LongString>,
    pub metas: Vec<MetaInput>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct SetSourceMetasInput {
    pub client_mutation_id: Option<String>,
    pub items: Vec<SetSourceMetasItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SetSourceMetasPayload {
    pub client_mutation_id: Option<String>,
    pub metas: Vec<SourceMetaType>,
    pub sources: Vec<SourceType>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "DeleteSourceMetasItemInput")]
pub struct DeleteSourceMetasItem {
    pub source_ids: Vec<LongString>,
    pub keys: Option<Vec<String>>,
    pub prefixes: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct DeleteSourceMetasInput {
    pub client_mutation_id: Option<String>,
    pub items: Vec<DeleteSourceMetasItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct DeleteSourceMetasPayload {
    pub client_mutation_id: Option<String>,
    pub metas: Vec<SourceMetaType>,
    pub sources: Vec<SourceType>,
}

graphql_enum! {
    pub enum FetchSourceMangaType {
        Search => "SEARCH",
        Popular => "POPULAR",
        Latest => "LATEST",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct FetchSourceMangaInput {
    pub client_mutation_id: Option<String>,
    pub source: LongString,
    #[graphql(name = "type")]
    pub fetch_type: FetchSourceMangaType,
    pub page: i32,
    pub query: Option<String>,
    pub filters: Option<Vec<FilterChange>>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct FetchSourceMangaPayload {
    pub client_mutation_id: Option<String>,
    pub mangas: Vec<MangaType>,
    pub has_next_page: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "SourcePreferenceChangeInput")]
pub struct SourcePreferenceChange {
    pub position: i32,
    pub switch_state: Option<bool>,
    pub check_box_state: Option<bool>,
    pub edit_text_state: Option<String>,
    pub list_state: Option<String>,
    pub multi_select_state: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct UpdateSourcePreferenceInput {
    pub client_mutation_id: Option<String>,
    pub source: LongString,
    pub change: SourcePreferenceChange,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct UpdateSourcePreferencePayload {
    pub client_mutation_id: Option<String>,
    pub preferences: Vec<Preference>,
    pub source: SourceType,
}

fn index_out_of_bounds(position: i32, len: usize) -> Error {
    Error::new(format!("Index {position} out of bounds for length {len}"))
}

fn expected_change(kind: &str, position: i32) -> Error {
    Error::new(format!(
        "Expected {kind} state change at position {position}"
    ))
}

fn core_filter_changes(
    filters: &[CoreFilter],
    changes: &[FilterChange],
) -> Result<Vec<CoreFilterChange>> {
    let mut out = Vec::new();
    for change in changes {
        let position = change.position;
        let filter = usize::try_from(position)
            .ok()
            .and_then(|index| filters.get(index))
            .ok_or_else(|| index_out_of_bounds(position, filters.len()))?;
        let core = match filter {
            CoreFilter::Header { .. } | CoreFilter::Separator { .. } => continue,
            CoreFilter::Select { .. } => CoreFilterChange {
                position,
                select_state: Some(
                    change
                        .select_state
                        .ok_or_else(|| expected_change("select", position))?,
                ),
                ..CoreFilterChange::default()
            },
            CoreFilter::Text { .. } => CoreFilterChange {
                position,
                text_state: Some(
                    change
                        .text_state
                        .clone()
                        .ok_or_else(|| expected_change("text", position))?,
                ),
                ..CoreFilterChange::default()
            },
            CoreFilter::CheckBox { .. } => CoreFilterChange {
                position,
                check_box_state: Some(
                    change
                        .check_box_state
                        .ok_or_else(|| expected_change("checkbox", position))?,
                ),
                ..CoreFilterChange::default()
            },
            CoreFilter::TriState { .. } => CoreFilterChange {
                position,
                tri_state: Some(core_tri_state(
                    change
                        .tri_state
                        .ok_or_else(|| expected_change("tri state", position))?,
                )),
                ..CoreFilterChange::default()
            },
            CoreFilter::Sort { .. } => {
                let sel = change
                    .sort_state
                    .ok_or_else(|| expected_change("sort", position))?;
                CoreFilterChange {
                    position,
                    sort_state: Some(CoreSortSelection {
                        index: sel.index,
                        ascending: sel.ascending,
                    }),
                    ..CoreFilterChange::default()
                }
            }
            CoreFilter::Group {
                filters: children, ..
            } => {
                let group_change = change.group_change.as_deref().ok_or_else(|| {
                    Error::new(format!("Expected group change at position {position}"))
                })?;
                match core_filter_changes(children, std::slice::from_ref(group_change))?
                    .into_iter()
                    .next()
                {
                    Some(child) => CoreFilterChange {
                        position,
                        group_change: Some(Box::new(child)),
                        ..CoreFilterChange::default()
                    },
                    None => continue,
                }
            }
        };
        out.push(core);
    }
    Ok(out)
}

fn core_tri_state(state: TriState) -> CoreTriState {
    match state {
        TriState::Ignore => CoreTriState::Ignore,
        TriState::Include => CoreTriState::Include,
        TriState::Exclude => CoreTriState::Exclude,
    }
}

fn extract_pref_value(pref: &CorePreference, change: &SourcePreferenceChange) -> Result<PrefValue> {
    match pref {
        CorePreference::SwitchPreference { .. } => change
            .switch_state
            .map(PrefValue::Bool)
            .ok_or_else(|| Error::new("Expected change to SwitchPreferenceCompat")),
        CorePreference::CheckBoxPreference { .. } => change
            .check_box_state
            .map(PrefValue::Bool)
            .ok_or_else(|| Error::new("Expected change to CheckBoxPreference")),
        CorePreference::EditTextPreference { .. } => change
            .edit_text_state
            .clone()
            .map(PrefValue::Text)
            .ok_or_else(|| Error::new("Expected change to EditTextPreference")),
        CorePreference::ListPreference { .. } => change
            .list_state
            .clone()
            .map(PrefValue::Text)
            .ok_or_else(|| Error::new("Expected change to ListPreference")),
        CorePreference::MultiSelectListPreference { .. } => change
            .multi_select_state
            .clone()
            .map(PrefValue::Multi)
            .ok_or_else(|| Error::new("Expected change to MultiSelectListPreference")),
    }
}

async fn load_sources_by_ids(
    conn: &crate::db::Connection,
    ids: &[i64],
    registry: Option<&Arc<SourceRegistry>>,
) -> Result<Vec<SourceType>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let in_clause = in_i64_ids("source.id", ids);
    let sql = format!(
        "SELECT {} FROM source INNER JOIN extension ON source.extension = extension.id WHERE {in_clause}",
        SourceType::SELECT_COLUMNS
    );
    let mut rows = conn
        .query(&sql, ())
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        let id = row_i64(&row, 0).map_err(Error::from)?;
        if seen.insert(id) {
            let runtime = registry.and_then(|reg| reg.get(id));
            out.push(SourceType::from_row(&row, runtime.as_deref()).map_err(Error::from)?);
        }
    }
    Ok(out)
}

#[derive(Default)]
pub struct SourceMutationRoot;

#[Object]
impl SourceMutationRoot {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn set_source_meta(
        &self,
        ctx: &Context<'_>,
        input: SetSourceMetaInput,
    ) -> Result<Option<SetSourceMetaPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let user_id = require_user_id(ctx)?;
                let conn = db_connection(ctx).await?;
                modify_source_meta(
                    &conn,
                    user_id,
                    input.meta.source_id.value(),
                    &input.meta.key,
                    &input.meta.value,
                )
                .await
                .map_err(|err| Error::new(err.to_string()))?;

                Ok(Some(SetSourceMetaPayload {
                    client_mutation_id: input.client_mutation_id,
                    meta: SourceMetaType {
                        key: input.meta.key,
                        value: input.meta.value,
                        source_id: input.meta.source_id,
                    },
                }))
            }
            .await,
        )
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn delete_source_meta(
        &self,
        ctx: &Context<'_>,
        input: DeleteSourceMetaInput,
    ) -> Result<Option<DeleteSourceMetaPayload>> {
        crate::graphql::errors::nullable_field(ctx, async {
            let user_id = require_user_id(ctx)?;
            let conn = db_connection(ctx).await?;
            let registry = ctx.data_opt::<Arc<SourceRegistry>>();
            let source_id = input.source_id.value();

            let mut rows = conn
                .query(
                    "SELECT meta_key, value, source_ref FROM sourcemeta WHERE user_id = ?1 AND source_ref = ?2 AND meta_key = ?3",
                    (user_id, source_id, input.key.as_str()),
                )
                .await
                .map_err(|err| Error::new(err.to_string()))?;
            let meta = match rows
                .next()
                .await
                .map_err(|err| Error::new(err.to_string()))?
            {
                Some(row) => Some(SourceMetaType::from_row(&row).map_err(Error::from)?),
                None => None,
            };

            conn.execute(
                "DELETE FROM sourcemeta WHERE user_id = ?1 AND source_ref = ?2 AND meta_key = ?3",
                (user_id, source_id, input.key.as_str()),
            )
            .await
            .map_err(|err| Error::new(err.to_string()))?;

            let source = load_sources_by_ids(&conn, &[source_id], registry)
                .await?
                .into_iter()
                .next();

            Ok(Some(DeleteSourceMetaPayload {
                client_mutation_id: input.client_mutation_id,
                meta,
                source,
            }))
        }.await)
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn set_source_metas(
        &self,
        ctx: &Context<'_>,
        input: SetSourceMetasInput,
    ) -> Result<Option<SetSourceMetasPayload>> {
        crate::graphql::errors::nullable_field(ctx, async {
            let user_id = require_user_id(ctx)?;
            let conn = db_connection(ctx).await?;
            let registry = ctx.data_opt::<Arc<SourceRegistry>>();

            let mut meta_by_source_id: HashMap<i64, HashMap<String, String>> = HashMap::new();
            for item in &input.items {
                for sid in &item.source_ids {
                    let entry = meta_by_source_id.entry(sid.value()).or_default();
                    for m in &item.metas {
                        entry.insert(m.key.clone(), m.value.clone());
                    }
                }
            }

            modify_source_metas(&conn, user_id, &meta_by_source_id)
                .await
                .map_err(|err| Error::new(err.to_string()))?;

            let all_source_ids: Vec<i64> = meta_by_source_id.keys().copied().collect();
            let all_meta_keys: Vec<String> = meta_by_source_id
                .values()
                .flat_map(|m| m.keys().cloned())
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();

            let mut updated_metas = Vec::new();
            if !all_source_ids.is_empty() && !all_meta_keys.is_empty() {
                let in_sources = in_i64_ids("source_ref", &all_source_ids);
                let key_placeholders = vec!["?"; all_meta_keys.len()].join(", ");
                let sql = format!(
                    "SELECT meta_key, value, source_ref FROM sourcemeta WHERE user_id = ? AND {in_sources} AND meta_key IN ({key_placeholders})"
                );
                let mut params = Vec::with_capacity(1 + all_meta_keys.len());
                params.push(SqlValue::Integer(i64::from(user_id)));
                for k in &all_meta_keys {
                    params.push(SqlValue::Text(k.clone()));
                }
                let mut rows = conn
                    .query(&sql, params)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
                while let Some(row) = rows
                    .next()
                    .await
                    .map_err(|err| Error::new(err.to_string()))?
                {
                    updated_metas.push(SourceMetaType::from_row(&row).map_err(Error::from)?);
                }
            }

            let sources = load_sources_by_ids(&conn, &all_source_ids, registry).await?;

            Ok(Some(SetSourceMetasPayload {
                client_mutation_id: input.client_mutation_id,
                metas: updated_metas,
                sources,
            }))
        }.await)
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn delete_source_metas(
        &self,
        ctx: &Context<'_>,
        input: DeleteSourceMetasInput,
    ) -> Result<Option<DeleteSourceMetasPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                for item in &input.items {
                    let has_keys = item.keys.as_ref().is_some_and(|k| !k.is_empty());
                    let has_prefixes = item.prefixes.as_ref().is_some_and(|p| !p.is_empty());
                    if !has_keys && !has_prefixes {
                        return Err(Error::new(
                            "Either 'keys' or 'prefixes' must be provided for each item",
                        ));
                    }
                }

                let user_id = require_user_id(ctx)?;
                let conn = db_connection(ctx).await?;
                let registry = ctx.data_opt::<Arc<SourceRegistry>>();

                let mut deleted_metas = Vec::new();
                let mut all_source_ids = HashSet::new();

                for item in &input.items {
                    let sids: Vec<i64> = item.source_ids.iter().map(LongString::value).collect();
                    all_source_ids.extend(sids.iter().copied());
                    if sids.is_empty() {
                        continue;
                    }
                    let in_sources = in_i64_ids("source_ref", &sids);

                    let mut key_parts = Vec::new();
                    let mut params = vec![SqlValue::Integer(i64::from(user_id))];

                    if let Some(ref keys) = item.keys
                        && !keys.is_empty()
                    {
                        let placeholders = vec!["?"; keys.len()].join(", ");
                        key_parts.push(format!("meta_key IN ({placeholders})"));
                        for k in keys {
                            params.push(SqlValue::Text(k.clone()));
                        }
                    }
                    if let Some(ref prefixes) = item.prefixes {
                        for p in prefixes.iter().filter(|p| !p.is_empty()) {
                            key_parts.push("meta_key LIKE ?".to_owned());
                            params.push(SqlValue::Text(format!("{p}%")));
                        }
                    }
                    if key_parts.is_empty() {
                        continue;
                    }
                    let key_cond = key_parts.join(" OR ");
                    let where_clause = format!("user_id = ? AND {in_sources} AND ({key_cond})");

                    let select_sql = format!(
                        "SELECT meta_key, value, source_ref FROM sourcemeta WHERE {where_clause}"
                    );
                    let mut rows = conn
                        .query(&select_sql, params.clone())
                        .await
                        .map_err(|err| Error::new(err.to_string()))?;
                    while let Some(row) = rows
                        .next()
                        .await
                        .map_err(|err| Error::new(err.to_string()))?
                    {
                        deleted_metas.push(SourceMetaType::from_row(&row).map_err(Error::from)?);
                    }

                    let delete_sql = format!("DELETE FROM sourcemeta WHERE {where_clause}");
                    conn.execute(&delete_sql, params)
                        .await
                        .map_err(|err| Error::new(err.to_string()))?;
                }

                let ids_vec: Vec<i64> = all_source_ids.into_iter().collect();
                let sources = load_sources_by_ids(&conn, &ids_vec, registry).await?;

                Ok(Some(DeleteSourceMetasPayload {
                    client_mutation_id: input.client_mutation_id,
                    metas: deleted_metas,
                    sources,
                }))
            }
            .await,
        )
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn fetch_source_manga(
        &self,
        ctx: &Context<'_>,
        input: FetchSourceMangaInput,
    ) -> Result<Option<FetchSourceMangaPayload>> {
        crate::graphql::errors::nullable_field(ctx, async {
            let user_id = require_user_id(ctx)?;
            let conn = db_connection(ctx).await?;
            let registry = ctx.data::<Arc<SourceRegistry>>()?;
            let source_id = input.source.value();
            let source = registry
                .get(source_id)
                .ok_or_else(|| Error::new(format!("Source not found: {source_id}")))?;

            let mangas_page = match input.fetch_type {
                FetchSourceMangaType::Search => {
                    let core_filters = source
                        .filters()
                        .await
                        .map_err(|err| Error::new(err.to_string()))?;
                    let changes = core_filter_changes(
                        &core_filters,
                        input.filters.as_deref().unwrap_or_default(),
                    )?;
                    source
                        .search(input.page, input.query.as_deref().unwrap_or(""), &changes)
                        .await
                        .map_err(|err| Error::new(err.to_string()))?
                }
                FetchSourceMangaType::Popular => source
                    .popular(input.page)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?,
                FetchSourceMangaType::Latest => {
                    if !source.info().supports_latest {
                        return Err(Error::new("Source does not support latest"));
                    }
                    source
                        .latest(input.page)
                        .await
                        .map_err(|err| Error::new(err.to_string()))?
                }
            };

            let manga_ids = insert_or_update(&conn, source_id, &mangas_page)
                .await
                .map_err(|err| Error::new(err.to_string()))?;

            let mut mangas = Vec::new();
            if !manga_ids.is_empty() {
                let in_clause = in_i32_ids("manga.id", &manga_ids);
                let sql = format!(
                    "SELECT {} FROM manga LEFT JOIN mangauser ON manga.id = mangauser.manga AND mangauser.user_id = ? WHERE {in_clause}",
                    MangaType::SELECT_COLUMNS
                );
                let mut rows = conn
                    .query(&sql, [i64::from(user_id)])
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
                let mut by_id = HashMap::new();
                while let Some(row) = rows
                    .next()
                    .await
                    .map_err(|err| Error::new(err.to_string()))?
                {
                    let manga = MangaType::from_row(&row).map_err(Error::from)?;
                    by_id.insert(manga.id, manga);
                }
                for id in &manga_ids {
                    if let Some(m) = by_id.remove(id) {
                        mangas.push(m);
                    }
                }
            }

            Ok(Some(FetchSourceMangaPayload {
                client_mutation_id: input.client_mutation_id,
                mangas,
                has_next_page: mangas_page.has_next_page,
            }))
        }.await)
    }

    #[graphql(
        guard = "RequirePermissions::new(&[UserPermission::ManageSourcePreferences])",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageSourcePreferences])
    )]
    async fn update_source_preference(
        &self,
        ctx: &Context<'_>,
        input: UpdateSourcePreferenceInput,
    ) -> Result<Option<UpdateSourcePreferencePayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let conn = db_connection(ctx).await?;
                let registry = ctx.data::<Arc<SourceRegistry>>()?;
                let source_id = input.source.value();
                let source = registry
                    .get(source_id)
                    .ok_or_else(|| Error::new(format!("Source not found: {source_id}")))?;

                let prefs = source
                    .preferences()
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
                let (position, target) = usize::try_from(input.change.position)
                    .ok()
                    .and_then(|index| prefs.get(index).map(|pref| (index, pref)))
                    .ok_or_else(|| index_out_of_bounds(input.change.position, prefs.len()))?;
                let pref_value = extract_pref_value(target, &input.change)?;
                let updated_prefs = source
                    .set_preference(position, pref_value)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
                registry.invalidate_filters(source_id);

                let source_type = load_sources_by_ids(&conn, &[source_id], Some(registry))
                    .await?
                    .into_iter()
                    .next()
                    .ok_or_else(|| Error::new(format!("Source not found: {source_id}")))?;

                Ok(Some(UpdateSourcePreferencePayload {
                    client_mutation_id: input.client_mutation_id,
                    preferences: updated_prefs.into_iter().map(preference_of).collect(),
                    source: source_type,
                }))
            }
            .await,
        )
    }
}
