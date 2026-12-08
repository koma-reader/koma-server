use crate::graphql::loaders::loader;
use async_graphql::{Context, InputObject, Object, Result};
use turso::Row;
use turso::Value as SqlValue;

use crate::graphql::context::db_connection;
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::{
    BooleanFilter, CompositeFilter, ContentWarning, ContentWarningFilter, IntFilter, LongFilter,
    SqlFragment, StringFilter, boolean_filter_to_sql, content_warning_filter_to_sql,
    long_filter_to_sql, string_filter_to_sql,
};
use crate::graphql::loaders::extension_data_loader::ExtensionDataLoader;
use crate::graphql::long_as_string::LongString;
use crate::graphql::order_by::{
    CursorCompare, OrderSpec, PaginationNeeds, SortOrder, build_order_by_sql,
    cursor_before_after_direction, cursor_key_value_escaped, greater_not_unique_sql,
    less_not_unique_sql,
};
use crate::graphql::types::extension_type::{ExtensionEdge, ExtensionNodeList, ExtensionType};
use crate::graphql::types::row_helpers::{loader_error, row_string};
use crate::local::LocalSource;

use super::{bound_keys, count_rows, limit_clause, page_info_for, query_all, where_clause};

graphql_enum! {
    pub enum ExtensionOrderBy {
        PkgName => "PKG_NAME",
        Name => "NAME",
        ApkName => "APK_NAME" deprecated "",
    }
}

impl ExtensionOrderBy {
    const fn column(self) -> &'static str {
        match self {
            Self::PkgName | Self::ApkName => "extension.pkg_name",
            Self::Name => "extension.name",
        }
    }

    fn as_cursor(self, item: &ExtensionType) -> Cursor {
        let value = match self {
            Self::PkgName => item.pkg_name.clone(),
            Self::Name => format!("{}\\-{}", item.pkg_name, item.name),
            Self::ApkName => format!(
                "{}\\-{}",
                item.pkg_name,
                item.apk_name.as_deref().unwrap_or("null")
            ),
        };
        Cursor::new(value)
    }

    fn cursor_fragment(self, compare: CursorCompare<'_>) -> SqlFragment {
        let (is_greater, cursor) = match compare {
            CursorCompare::Greater(c) => (true, c),
            CursorCompare::Less(c) => (false, c),
        };
        match self {
            Self::PkgName | Self::ApkName => {
                let op = if is_greater { ">" } else { "<" };
                SqlFragment::new(
                    format!("extension.pkg_name {op} ?"),
                    vec![SqlValue::Text(cursor.value().to_owned())],
                )
            }
            Self::Name => {
                let (key_str, val_str) = cursor_key_value_escaped(cursor);
                let val = SqlValue::Text(val_str.to_owned());
                let key = SqlValue::Text(key_str.to_owned());
                if is_greater {
                    greater_not_unique_sql("extension.name", "extension.pkg_name", val, key)
                } else {
                    less_not_unique_sql("extension.name", "extension.pkg_name", val, key)
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "ExtensionOrderInput")]
pub struct ExtensionOrder {
    pub by: ExtensionOrderBy,
    pub by_type: Option<SortOrder>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "ExtensionConditionInput")]
pub struct ExtensionCondition {
    pub store_index_url: Option<String>,
    #[graphql(deprecation = ", replace with storeIndexUrl")]
    pub repo: Option<String>,
    pub apk_name: Option<String>,
    pub icon_url: Option<String>,
    pub name: Option<String>,
    pub pkg_name: Option<String>,
    pub apk_url: Option<String>,
    pub jar_url: Option<String>,
    pub extension_lib: Option<String>,
    pub version_name: Option<String>,
    pub version_code: Option<i32>,
    pub version_code_long: Option<LongString>,
    pub lang: Option<String>,
    #[graphql(deprecation = ", replace with contentWarning")]
    pub is_nsfw: Option<bool>,
    pub content_warning: Option<ContentWarning>,
    pub is_installed: Option<bool>,
    pub has_update: Option<bool>,
    pub is_obsolete: Option<bool>,
}

impl ExtensionCondition {
    fn to_sql(&self) -> Option<SqlFragment> {
        let mut frags = Vec::new();
        let text_fields: [(&str, Option<&String>); 11] = [
            ("extension.store_index_url", self.store_index_url.as_ref()),
            ("extension.store_index_url", self.repo.as_ref()),
            ("extension.apk_name", self.apk_name.as_ref()),
            ("extension.icon_url", self.icon_url.as_ref()),
            ("extension.apk_url", self.apk_url.as_ref()),
            ("extension.jar_url", self.jar_url.as_ref()),
            ("extension.name", self.name.as_ref()),
            ("extension.pkg_name", self.pkg_name.as_ref()),
            ("extension.extension_lib", self.extension_lib.as_ref()),
            ("extension.version_name", self.version_name.as_ref()),
            ("extension.lang", self.lang.as_ref()),
        ];
        for (col, val) in text_fields {
            if let Some(v) = val {
                frags.push(SqlFragment::new(
                    format!("{col} = ?"),
                    vec![SqlValue::Text(v.clone())],
                ));
            }
        }
        if let Some(vc) = self.version_code {
            frags.push(SqlFragment::new(
                "extension.version_code = ?",
                vec![SqlValue::Integer(i64::from(vc))],
            ));
        }
        if let Some(vcl) = self.version_code_long {
            frags.push(SqlFragment::new(
                "extension.version_code = ?",
                vec![SqlValue::Integer(vcl.value())],
            ));
        }
        if let Some(is_nsfw) = self.is_nsfw {
            let cw = if is_nsfw {
                ContentWarning::Mixed.ordinal()
            } else {
                ContentWarning::Safe.ordinal()
            };
            frags.push(SqlFragment::new(
                "extension.content_warning = ?",
                vec![SqlValue::Integer(i64::from(cw))],
            ));
        }
        if let Some(cw) = self.content_warning {
            frags.push(SqlFragment::new(
                "extension.content_warning = ?",
                vec![SqlValue::Integer(i64::from(cw.ordinal()))],
            ));
        }
        for (col, val) in [
            ("extension.is_installed", self.is_installed),
            ("extension.has_update", self.has_update),
            ("extension.is_obsolete", self.is_obsolete),
        ] {
            if let Some(b) = val {
                frags.push(SqlFragment::new(
                    format!("{col} = ?"),
                    vec![SqlValue::Integer(i64::from(b))],
                ));
            }
        }
        SqlFragment::and_all(frags)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "ExtensionFilterInput")]
pub struct ExtensionFilter {
    pub store_index_url: Option<StringFilter>,
    #[graphql(deprecation = ", replace with storeIndexUrl")]
    pub repo: Option<StringFilter>,
    pub apk_name: Option<StringFilter>,
    pub icon_url: Option<StringFilter>,
    pub name: Option<StringFilter>,
    pub pkg_name: Option<StringFilter>,
    pub apk_url: Option<StringFilter>,
    pub jar_url: Option<StringFilter>,
    pub version_name: Option<StringFilter>,
    pub extension_lib: Option<StringFilter>,
    #[graphql(deprecation = ", replace with versionCodeLong")]
    pub version_code: Option<IntFilter>,
    pub version_code_long: Option<LongFilter>,
    pub lang: Option<StringFilter>,
    #[graphql(deprecation = ", replace with contentWarning")]
    pub is_nsfw: Option<BooleanFilter>,
    pub content_warning: Option<ContentWarningFilter>,
    pub is_installed: Option<BooleanFilter>,
    pub has_update: Option<BooleanFilter>,
    pub is_obsolete: Option<BooleanFilter>,
    pub and: Option<Vec<Self>>,
    pub or: Option<Vec<Self>>,
    pub not: Option<Box<Self>>,
}

impl CompositeFilter<()> for ExtensionFilter {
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
        let str_filters: [(&str, Option<&StringFilter>); 11] = [
            ("extension.store_index_url", self.store_index_url.as_ref()),
            ("extension.store_index_url", self.repo.as_ref()),
            ("extension.apk_name", self.apk_name.as_ref()),
            ("extension.icon_url", self.icon_url.as_ref()),
            ("extension.name", self.name.as_ref()),
            ("extension.pkg_name", self.pkg_name.as_ref()),
            ("extension.apk_url", self.apk_url.as_ref()),
            ("extension.jar_url", self.jar_url.as_ref()),
            ("extension.extension_lib", self.extension_lib.as_ref()),
            ("extension.version_name", self.version_name.as_ref()),
            ("extension.lang", self.lang.as_ref()),
        ];
        for (col, f) in str_filters {
            if let Some(sf) = f
                && let Some(frag) = string_filter_to_sql(col, sf)
            {
                frags.push(frag);
            }
        }
        if let Some(ref lf) = self.version_code_long
            && let Some(frag) = long_filter_to_sql("extension.version_code", lf)
        {
            frags.push(frag);
        }
        if let Some(ref cwf) = self.content_warning
            && let Some(frag) = content_warning_filter_to_sql("extension.content_warning", cwf)
        {
            frags.push(frag);
        }
        for (col, f) in [
            ("extension.is_installed", self.is_installed.as_ref()),
            ("extension.has_update", self.has_update.as_ref()),
            ("extension.is_obsolete", self.is_obsolete.as_ref()),
        ] {
            if let Some(bf) = f
                && let Some(frag) = boolean_filter_to_sql(col, bf)
            {
                frags.push(frag);
            }
        }
        frags
    }
}

fn extension_pkg_name_key(row: &Row) -> std::result::Result<String, crate::graphql::Error> {
    row_string(row, 0)
}

fn extension_base_where(
    condition: Option<&ExtensionCondition>,
    filter: Option<&ExtensionFilter>,
) -> Option<SqlFragment> {
    let mut parts = vec![SqlFragment::new(
        "extension.name != ?",
        vec![SqlValue::Text(LocalSource::EXTENSION_NAME.to_owned())],
    )];
    if let Some(frag) = condition.and_then(ExtensionCondition::to_sql) {
        parts.push(frag);
    }
    if let Some(frag) = filter.and_then(|flt| flt.to_sql(&())) {
        parts.push(frag);
    }
    SqlFragment::and_all(parts)
}

fn extension_order_specs(
    order: &[ExtensionOrder],
    order_by: Option<ExtensionOrderBy>,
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
        column: ExtensionOrderBy::PkgName.column(),
        sort_order: Some(SortOrder::Asc),
    });
    specs
}

fn extension_edges(results: &[ExtensionType], order: ExtensionOrderBy) -> Vec<ExtensionEdge> {
    match (results.first(), results.last()) {
        (Some(first), Some(last)) => vec![
            ExtensionEdge {
                cursor: order.as_cursor(first),
                node: first.clone(),
            },
            ExtensionEdge {
                cursor: order.as_cursor(last),
                node: last.clone(),
            },
        ],
        _ => Vec::new(),
    }
}

#[derive(Default)]
pub struct ExtensionQueryRoot;

fn extension_projection(ctx: &Context<'_>) -> (std::borrow::Cow<'static, str>, bool, bool) {
    let requested = |name| crate::graphql::order_by::list_node_selects(ctx, name);
    let needs_store =
        requested("storeIndexUrl") || requested("repo") || requested("extensionStore");
    let columns = if needs_store {
        std::borrow::Cow::Borrowed(ExtensionType::SELECT_COLUMNS)
    } else {
        std::borrow::Cow::Owned(ExtensionType::SELECT_COLUMNS.replacen(
            "extension.store_index_url",
            "NULL",
            1,
        ))
    };
    let needs_repo = requested("repo");
    let needs_icon = requested("iconUrl");
    (columns, needs_repo, needs_icon)
}

#[Object]
impl ExtensionQueryRoot {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn extension(&self, ctx: &Context<'_>, pkg_name: String) -> Result<ExtensionType> {
        let loader = loader::<ExtensionDataLoader>(ctx)?;
        loader
            .load_one(pkg_name.clone())
            .await
            .map_err(loader_error)?
            .ok_or_else(|| {
                crate::graphql::errors::loader_not_found(format!("Extension not found: {pkg_name}"))
            })
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL root field signature matches Kotlin schema"
    )]
    async fn extensions(
        &self,
        ctx: &Context<'_>,
        condition: Option<ExtensionCondition>,
        filter: Option<ExtensionFilter>,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by: Option<
            ExtensionOrderBy,
        >,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by_type: Option<
            SortOrder,
        >,
        order: Option<Vec<ExtensionOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<ExtensionNodeList> {
        crate::graphql::query_results::check_page_args(first, last, offset)?;
        let conn = db_connection(ctx).await?;
        let base = extension_base_where(condition.as_ref(), filter.as_ref());
        let specs = extension_order_specs(
            order.as_deref().unwrap_or_default(),
            order_by,
            order_by_type,
        );
        let has_before_or_last = before.is_some() || last.is_some();
        let order_sql = build_order_by_sql(&specs, has_before_or_last, false);
        let reverse_order_sql = build_order_by_sql(&specs, has_before_or_last, true);
        let needs = PaginationNeeds::from_context(ctx);
        let (where_sql, base_params) = where_clause(base.as_ref());

        let total = if needs.total {
            let count_sql = format!("SELECT COUNT(*) FROM extension{where_sql}");
            count_rows(&conn, &count_sql, base_params.clone()).await?
        } else {
            0
        };
        let first_sql = needs.previous.then(|| {
            format!(
                "SELECT extension.pkg_name FROM extension{where_sql} ORDER BY {order_sql} LIMIT 1"
            )
        });
        let last_sql = needs.next.then(|| format!(
            "SELECT extension.pkg_name FROM extension{where_sql} ORDER BY {reverse_order_sql} LIMIT 1"
        ));
        let keys = bound_keys(
            &conn,
            first_sql,
            last_sql,
            &base_params,
            extension_pkg_name_key,
        )
        .await?;

        let primary_order_by = order
            .as_deref()
            .and_then(|o| o.first())
            .map_or(ExtensionOrderBy::PkgName, |o| o.by);
        let primary_order_type = order
            .as_deref()
            .and_then(|o| o.first())
            .and_then(|o| o.by_type);
        let cursor_frag =
            cursor_before_after_direction(before.as_ref(), after.as_ref(), primary_order_type)
                .map(|cmp| primary_order_by.cursor_fragment(cmp));
        let final_where = match (base, cursor_frag) {
            (Some(a), Some(b)) => Some(a.and(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let (final_where_sql, mut params) = where_clause(final_where.as_ref());
        let limit_sql = limit_clause(first, last, offset, &mut params);

        let (columns, needs_repo, needs_icon) = extension_projection(ctx);
        let query_sql = format!(
            "SELECT {columns} FROM extension{final_where_sql} ORDER BY {order_sql}{limit_sql}"
        );
        let results = query_all(&conn, &query_sql, params, |row| {
            ExtensionType::from_row_projected(row, 0, needs_repo, needs_icon)
        })
        .await?;

        let edges = extension_edges(&results, primary_order_by);
        let page_info = page_info_for(
            keys,
            &results,
            |ext| ext.pkg_name.clone(),
            |ext| primary_order_by.as_cursor(ext),
        );
        Ok(ExtensionNodeList {
            nodes: results,
            edges,
            page_info,
            total_count: i32::try_from(total).unwrap_or(i32::MAX),
        })
    }
}
