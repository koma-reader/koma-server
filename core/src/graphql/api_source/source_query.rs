use crate::graphql::loaders::loader;
use std::sync::Arc;

use async_graphql::{Context, Error, InputObject, Object, Result};
use turso::Row;
use turso::Value as SqlValue;

use crate::graphql::context::db_connection;
use crate::graphql::context::require_user_id;
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::{
    BooleanFilter, CompositeFilter, ContentWarning, ContentWarningFilter, LongFilter, SqlFragment,
    StringFilter, content_warning_filter_to_sql, long_filter_to_sql, string_filter_to_sql,
};
use crate::graphql::loaders::source_data_loader::SourceDataLoader;
use crate::graphql::long_as_string::LongString;
use crate::graphql::order_by::{
    CursorCompare, OrderSpec, PaginationNeeds, SortOrder, build_order_by_sql,
    cursor_before_after_direction, cursor_key_value, greater_not_unique_sql, less_not_unique_sql,
};
use crate::graphql::types::chapter_type::ChapterType;
use crate::graphql::types::manga_type::MangaType;
use crate::graphql::types::row_helpers::{loader_error, row_i64};
use crate::graphql::types::source_type::{SourceEdge, SourceNodeList, SourceType};
use crate::graphql::types::tachiyomix_types::ResolvedSourceResourceType;
use crate::manga::insert_or_update;
use crate::source::SourceRegistry;
use crate::source::{MangasPage, ResolvedResource};

use super::{bound_keys, count_rows, limit_clause, page_info_for, query_all, where_clause};

graphql_enum! {
    pub enum SourceOrderBy {
        Id => "ID",
        Name => "NAME",
        Lang => "LANG",
    }
}

impl SourceOrderBy {
    const fn column(self) -> &'static str {
        match self {
            Self::Id => "source.id",
            Self::Name => "source.name",
            Self::Lang => "source.lang",
        }
    }

    fn as_cursor(self, item: &SourceType) -> Cursor {
        let value = match self {
            Self::Id => item.id.value().to_string(),
            Self::Name => format!("{}-{}", item.id.value(), item.name),
            Self::Lang => format!("{}-{}", item.id.value(), item.lang),
        };
        Cursor::new(value)
    }

    fn cursor_fragment(self, compare: CursorCompare<'_>) -> Result<SqlFragment> {
        let (is_greater, cursor) = match compare {
            CursorCompare::Greater(c) => (true, c),
            CursorCompare::Less(c) => (false, c),
        };
        match self {
            Self::Id => {
                let id = cursor
                    .value()
                    .parse::<i64>()
                    .map_err(|_| Error::new(format!("Invalid cursor: {}", cursor.value())))?;
                let op = if is_greater { ">" } else { "<" };
                Ok(SqlFragment::new(
                    format!("source.id {op} ?"),
                    vec![SqlValue::Integer(id)],
                ))
            }
            Self::Name | Self::Lang => {
                let (key_str, val_str) = cursor_key_value(cursor);
                let id = key_str
                    .parse::<i64>()
                    .map_err(|_| Error::new(format!("Invalid cursor: {}", cursor.value())))?;
                let col = self.column();
                let val = SqlValue::Text(val_str.to_owned());
                let id_val = SqlValue::Integer(id);
                Ok(if is_greater {
                    greater_not_unique_sql(col, "source.id", val, id_val)
                } else {
                    less_not_unique_sql(col, "source.id", val, id_val)
                })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "SourceOrderInput")]
pub struct SourceOrder {
    pub by: SourceOrderBy,
    pub by_type: Option<SortOrder>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "SourceConditionInput")]
pub struct SourceCondition {
    pub id: Option<LongString>,
    pub name: Option<String>,
    pub lang: Option<String>,
    #[graphql(
        deprecation = "replace with contentWarning == ContentRating.MIXED, replace with contentWarning"
    )]
    pub is_nsfw: Option<bool>,
    pub content_warning: Option<ContentWarning>,
}

impl SourceCondition {
    fn to_sql(&self) -> Option<SqlFragment> {
        let mut frags = Vec::new();
        if let Some(id) = self.id {
            frags.push(SqlFragment::new(
                "source.id = ?",
                vec![SqlValue::Integer(id.value())],
            ));
        }
        if let Some(ref name) = self.name {
            frags.push(SqlFragment::new(
                "source.name = ?",
                vec![SqlValue::Text(name.clone())],
            ));
        }
        if let Some(ref lang) = self.lang {
            frags.push(SqlFragment::new(
                "source.lang = ?",
                vec![SqlValue::Text(lang.clone())],
            ));
        }
        if let Some(is_nsfw) = self.is_nsfw {
            let op = if is_nsfw { ">=" } else { "<" };
            frags.push(SqlFragment::new(
                format!("source.content_warning {op} ?"),
                vec![SqlValue::Integer(i64::from(
                    ContentWarning::Mixed.ordinal(),
                ))],
            ));
        }
        if let Some(cw) = self.content_warning {
            frags.push(SqlFragment::new(
                "source.content_warning = ?",
                vec![SqlValue::Integer(i64::from(cw.ordinal()))],
            ));
        }
        SqlFragment::and_all(frags)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "SourceFilterInput")]
pub struct SourceFilter {
    pub id: Option<LongFilter>,
    pub name: Option<StringFilter>,
    pub lang: Option<StringFilter>,
    #[graphql(deprecation = "replace with contentWarning, replace with contentWarning")]
    pub is_nsfw: Option<BooleanFilter>,
    pub content_warning: Option<ContentWarningFilter>,
    pub and: Option<Vec<Self>>,
    pub or: Option<Vec<Self>>,
    pub not: Option<Box<Self>>,
}

impl CompositeFilter<()> for SourceFilter {
    fn and_filters(&self) -> Option<&[Self]> {
        self.and.as_deref()
    }

    fn or_filters(&self) -> Option<&[Self]> {
        self.or.as_deref()
    }

    fn not_filter(&self) -> Option<&Self> {
        self.not.as_deref()
    }

    fn field_fragments(&self, _context: &()) -> Vec<SqlFragment> {
        let mut frags = Vec::new();
        if let Some(ref f) = self.id
            && let Some(frag) = long_filter_to_sql("source.id", f)
        {
            frags.push(frag);
        }
        if let Some(ref f) = self.name
            && let Some(frag) = string_filter_to_sql("source.name", f)
        {
            frags.push(frag);
        }
        if let Some(ref f) = self.lang
            && let Some(frag) = string_filter_to_sql("source.lang", f)
        {
            frags.push(frag);
        }
        if let Some(ref f) = self.content_warning
            && let Some(frag) = content_warning_filter_to_sql("source.content_warning", f)
        {
            frags.push(frag);
        }
        frags
    }
}

fn source_id_key(row: &Row) -> std::result::Result<i64, crate::graphql::Error> {
    row_i64(row, 0)
}

fn source_base_where(
    condition: Option<&SourceCondition>,
    filter: Option<&SourceFilter>,
) -> Option<SqlFragment> {
    let mut parts = Vec::new();
    if let Some(frag) = condition.and_then(SourceCondition::to_sql) {
        parts.push(frag);
    }
    if let Some(frag) = filter.and_then(|flt| flt.to_sql(&())) {
        parts.push(frag);
    }
    SqlFragment::and_all(parts)
}

fn source_order_specs(
    order: &[SourceOrder],
    order_by: Option<SourceOrderBy>,
    order_by_type: Option<SortOrder>,
) -> Vec<OrderSpec<'static>> {
    let mut specs: Vec<OrderSpec<'static>> = order
        .iter()
        .map(|o| OrderSpec {
            column: o.by.column(),
            sort_order: o.by_type,
        })
        .collect();
    if let Some(ob) = order_by {
        specs.push(OrderSpec {
            column: ob.column(),
            sort_order: order_by_type,
        });
    }
    specs.push(OrderSpec {
        column: SourceOrderBy::Id.column(),
        sort_order: Some(SortOrder::Asc),
    });
    specs
}

fn source_edges(results: &[SourceType], order: SourceOrderBy) -> Vec<SourceEdge> {
    match (results.first(), results.last()) {
        (Some(first), Some(last)) => vec![
            SourceEdge {
                cursor: order.as_cursor(first),
                node: first.clone(),
            },
            SourceEdge {
                cursor: order.as_cursor(last),
                node: last.clone(),
            },
        ],
        _ => Vec::new(),
    }
}

#[derive(Default)]
pub struct SourceQueryRoot;

#[Object]
impl SourceQueryRoot {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn source(&self, ctx: &Context<'_>, id: LongString) -> Result<SourceType> {
        let loader = loader::<SourceDataLoader>(ctx)?;
        loader
            .load_one(id.value())
            .await
            .map_err(loader_error)?
            .ok_or_else(|| {
                crate::graphql::errors::loader_not_found(format!(
                    "Source not found: {}",
                    id.value()
                ))
            })
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL root field signature matches Kotlin schema"
    )]
    async fn sources(
        &self,
        ctx: &Context<'_>,
        condition: Option<SourceCondition>,
        filter: Option<SourceFilter>,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by: Option<
            SourceOrderBy,
        >,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by_type: Option<
            SortOrder,
        >,
        order: Option<Vec<SourceOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<SourceNodeList> {
        crate::graphql::query_results::check_page_args(first, last, offset)?;
        let conn = db_connection(ctx).await?;
        let registry = ctx.data_opt::<Arc<SourceRegistry>>();
        let base = source_base_where(condition.as_ref(), filter.as_ref());
        let specs = source_order_specs(
            order.as_deref().unwrap_or_default(),
            order_by,
            order_by_type,
        );
        let has_before_or_last = before.is_some() || last.is_some();
        let order_sql = build_order_by_sql(&specs, has_before_or_last, false);
        let reverse_order_sql = build_order_by_sql(&specs, has_before_or_last, true);
        let needs = PaginationNeeds::from_context(ctx);
        let from = "FROM source INNER JOIN extension ON source.extension = extension.id";
        let (where_sql, base_params) = where_clause(base.as_ref());

        let total = if needs.total {
            let count_sql = format!("SELECT COUNT(*) {from}{where_sql}");
            count_rows(&conn, &count_sql, base_params.clone()).await?
        } else {
            0
        };
        let first_sql = needs
            .previous
            .then(|| format!("SELECT source.id {from}{where_sql} ORDER BY {order_sql} LIMIT 1"));
        let last_sql = needs.next.then(|| {
            format!("SELECT source.id {from}{where_sql} ORDER BY {reverse_order_sql} LIMIT 1")
        });
        let keys = bound_keys(&conn, first_sql, last_sql, &base_params, source_id_key).await?;

        let primary_order_by = order
            .as_deref()
            .and_then(|o| o.first())
            .map_or(SourceOrderBy::Id, |o| o.by);
        let primary_order_type = order
            .as_deref()
            .and_then(|o| o.first())
            .and_then(|o| o.by_type);
        let cursor_frag =
            cursor_before_after_direction(before.as_ref(), after.as_ref(), primary_order_type)
                .map(|cmp| primary_order_by.cursor_fragment(cmp))
                .transpose()?;
        let final_where = match (base, cursor_frag) {
            (Some(a), Some(b)) => Some(a.and(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let (final_where_sql, mut params) = where_clause(final_where.as_ref());
        let limit_sql = limit_clause(first, last, offset, &mut params);

        let query_sql = format!(
            "SELECT {} {from}{final_where_sql} ORDER BY {order_sql}{limit_sql}",
            SourceType::SELECT_COLUMNS
        );
        let results = query_all(&conn, &query_sql, params, |row| {
            let id = row_i64(row, 0)?;
            let runtime = registry.and_then(|reg| reg.get(id));
            SourceType::from_row(row, runtime.as_deref())
        })
        .await?;

        let edges = source_edges(&results, primary_order_by);
        let page_info = page_info_for(
            keys,
            &results,
            |source| source.id.value(),
            |source| primary_order_by.as_cursor(source),
        );
        Ok(SourceNodeList {
            nodes: results,
            edges,
            page_info,
            total_count: i32::try_from(total).unwrap_or(i32::MAX),
        })
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn resolve_source_url(
        &self,
        ctx: &Context<'_>,
        source_id: LongString,
        url: String,
    ) -> Result<Option<ResolvedSourceResourceType>> {
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;
        let registry = ctx.data::<Arc<SourceRegistry>>()?;
        let sid = source_id.value();
        let source = registry
            .get(sid)
            .ok_or_else(|| Error::new(format!("Source not found: {sid}")))?;
        let resolved = source
            .resolve(&url)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let ResolvedResource::Manga { manga, chapter } = resolved;
        let page = MangasPage {
            mangas: vec![manga],
            has_next_page: false,
        };
        let manga_ids = insert_or_update(&conn, sid, &page)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let Some(&manga_id) = manga_ids.first() else {
            return Ok(None);
        };
        let manga_sql = format!(
            "SELECT {} FROM manga LEFT JOIN mangauser ON manga.id = mangauser.manga AND mangauser.user_id = ?1 WHERE manga.id = ?2 LIMIT 1",
            MangaType::SELECT_COLUMNS
        );
        let mut manga_rows = conn
            .query(&manga_sql, (i64::from(user_id), i64::from(manga_id)))
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let Some(manga_row) = manga_rows
            .next()
            .await
            .map_err(|err| Error::new(err.to_string()))?
        else {
            return Ok(None);
        };
        let manga_type = MangaType::from_row(&manga_row).map_err(Error::from)?;
        let chapter_type = if let Some(ch) = chapter {
            let ch_sql = format!(
                "SELECT {} FROM chapter LEFT JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = ?1 WHERE chapter.manga = ?2 AND chapter.url = ?3 LIMIT 1",
                ChapterType::SELECT_COLUMNS
            );
            let mut ch_rows = conn
                .query(
                    &ch_sql,
                    (i64::from(user_id), i64::from(manga_id), ch.url.as_str()),
                )
                .await
                .map_err(|err| Error::new(err.to_string()))?;
            match ch_rows
                .next()
                .await
                .map_err(|err| Error::new(err.to_string()))?
            {
                Some(row) => Some(ChapterType::from_row(&row).map_err(Error::from)?),
                None => None,
            }
        } else {
            None
        };
        Ok(Some(ResolvedSourceResourceType {
            manga: manga_type,
            chapter: chapter_type,
        }))
    }
}
