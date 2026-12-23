use async_graphql::InputObject;
use turso::Value as SqlValue;

use super::auth::UserPermission;
use super::long_as_string::LongString;

graphql_enum! {
    pub enum ContentWarning {
        Safe => "SAFE",
        Mixed => "MIXED",
        Nsfw => "NSFW",
    }
}

impl ContentWarning {
    #[must_use]
    pub const fn ordinal(self) -> i32 {
        match self {
            Self::Safe => 0,
            Self::Mixed => 1,
            Self::Nsfw => 2,
        }
    }
}

impl From<crate::extension::ContentWarning> for ContentWarning {
    fn from(value: crate::extension::ContentWarning) -> Self {
        match value {
            crate::extension::ContentWarning::Safe => Self::Safe,
            crate::extension::ContentWarning::Mixed => Self::Mixed,
            crate::extension::ContentWarning::Nsfw => Self::Nsfw,
        }
    }
}

impl From<ContentWarning> for crate::extension::ContentWarning {
    fn from(value: ContentWarning) -> Self {
        match value {
            ContentWarning::Safe => Self::Safe,
            ContentWarning::Mixed => Self::Mixed,
            ContentWarning::Nsfw => Self::Nsfw,
        }
    }
}

impl UserPermission {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InstallExtensions => "INSTALL_EXTENSIONS",
            Self::InstallExternalExtensions => "INSTALL_EXTERNAL_EXTENSIONS",
            Self::UninstallExtensions => "UNINSTALL_EXTENSIONS",
            Self::DownloadChapters => "DOWNLOAD_CHAPTERS",
            Self::AccessNsfw => "ACCESS_NSFW",
            Self::ManageSettings => "MANAGE_SETTINGS",
            Self::ManageUsers => "MANAGE_USERS",
            Self::ManageExtensionStores => "MANAGE_EXTENSION_STORES",
            Self::ManageSourcePreferences => "MANAGE_SOURCE_PREFERENCES",
            Self::ManageCache => "MANAGE_CACHE",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SqlFragment {
    pub sql: String,
    pub params: Vec<SqlValue>,
}

impl SqlFragment {
    #[must_use]
    pub fn new(sql: impl Into<String>, params: Vec<SqlValue>) -> Self {
        Self {
            sql: sql.into(),
            params,
        }
    }

    #[must_use]
    pub fn and(mut self, other: Self) -> Self {
        self.sql = format!("({}) AND ({})", self.sql, other.sql);
        self.params.extend(other.params);
        self
    }

    #[must_use]
    pub fn or(mut self, other: Self) -> Self {
        self.sql = format!("({}) OR ({})", self.sql, other.sql);
        self.params.extend(other.params);
        self
    }

    #[must_use]
    pub fn negate(self) -> Self {
        Self {
            sql: format!("NOT ({})", self.sql),
            params: self.params,
        }
    }

    #[must_use]
    pub fn and_all(fragments: Vec<Self>) -> Option<Self> {
        fragments.into_iter().reduce(Self::and)
    }

    #[must_use]
    pub fn or_all(fragments: Vec<Self>) -> Option<Self> {
        fragments.into_iter().reduce(Self::or)
    }
}

#[macro_export]
macro_rules! composite_filter_methods {
    () => {
        fn and_filters(&self) -> Option<&[Self]> {
            self.and.as_deref()
        }

        fn or_filters(&self) -> Option<&[Self]> {
            self.or.as_deref()
        }

        fn not_filter(&self) -> Option<&Self> {
            self.not.as_deref()
        }
    };
}

pub trait CompositeFilter<V>: Sized {
    fn and_filters(&self) -> Option<&[Self]>;
    fn or_filters(&self) -> Option<&[Self]>;
    fn not_filter(&self) -> Option<&Self>;
    fn field_fragments(&self, context: &V) -> Vec<SqlFragment>;

    fn to_sql(&self, context: &V) -> Option<SqlFragment> {
        let mut acc: Option<SqlFragment> = None;
        for fragment in self.field_fragments(context) {
            acc = Some(match acc {
                Some(prev) => prev.and(fragment),
                None => fragment,
            });
        }
        if let Some(and_list) = self.and_filters() {
            for child in and_list {
                if let Some(fragment) = child.to_sql(context) {
                    acc = Some(match acc {
                        Some(prev) => prev.and(fragment),
                        None => fragment,
                    });
                }
            }
        }
        if let Some(or_list) = self.or_filters() {
            for child in or_list {
                if let Some(fragment) = child.to_sql(context) {
                    acc = Some(match acc {
                        Some(prev) => prev.or(fragment),
                        None => fragment,
                    });
                }
            }
        }
        if let Some(not_child) = self.not_filter()
            && let Some(fragment) = not_child.to_sql(context)
        {
            let negated = fragment.negate();
            acc = Some(match acc {
                Some(prev) => prev.and(negated),
                None => negated,
            });
        }
        acc
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "LongFilterInput")]
pub struct LongFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<LongString>,
    pub not_equal_to: Option<LongString>,
    pub not_equal_to_all: Option<Vec<LongString>>,
    pub not_equal_to_any: Option<Vec<LongString>>,
    pub distinct_from: Option<LongString>,
    pub distinct_from_all: Option<Vec<LongString>>,
    pub distinct_from_any: Option<Vec<LongString>>,
    pub not_distinct_from: Option<LongString>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<LongString>>,
    pub not_in: Option<Vec<LongString>>,
    pub less_than: Option<LongString>,
    pub less_than_or_equal_to: Option<LongString>,
    pub greater_than: Option<LongString>,
    pub greater_than_or_equal_to: Option<LongString>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "BooleanFilterInput")]
pub struct BooleanFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<bool>,
    pub not_equal_to: Option<bool>,
    pub not_equal_to_all: Option<Vec<bool>>,
    pub not_equal_to_any: Option<Vec<bool>>,
    pub distinct_from: Option<bool>,
    pub distinct_from_all: Option<Vec<bool>>,
    pub distinct_from_any: Option<Vec<bool>>,
    pub not_distinct_from: Option<bool>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<bool>>,
    pub not_in: Option<Vec<bool>>,
    pub less_than: Option<bool>,
    pub less_than_or_equal_to: Option<bool>,
    pub greater_than: Option<bool>,
    pub greater_than_or_equal_to: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "IntFilterInput")]
pub struct IntFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<i32>,
    pub not_equal_to: Option<i32>,
    pub not_equal_to_all: Option<Vec<i32>>,
    pub not_equal_to_any: Option<Vec<i32>>,
    pub distinct_from: Option<i32>,
    pub distinct_from_all: Option<Vec<i32>>,
    pub distinct_from_any: Option<Vec<i32>>,
    pub not_distinct_from: Option<i32>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<i32>>,
    pub not_in: Option<Vec<i32>>,
    pub less_than: Option<i32>,
    pub less_than_or_equal_to: Option<i32>,
    pub greater_than: Option<i32>,
    pub greater_than_or_equal_to: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, InputObject)]
pub struct FloatFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<f32>,
    pub not_equal_to: Option<f32>,
    pub not_equal_to_all: Option<Vec<f32>>,
    pub not_equal_to_any: Option<Vec<f32>>,
    pub distinct_from: Option<f32>,
    pub distinct_from_all: Option<Vec<f32>>,
    pub distinct_from_any: Option<Vec<f32>>,
    pub not_distinct_from: Option<f32>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<f32>>,
    pub not_in: Option<Vec<f32>>,
    pub less_than: Option<f32>,
    pub less_than_or_equal_to: Option<f32>,
    pub greater_than: Option<f32>,
    pub greater_than_or_equal_to: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, InputObject)]
#[graphql(name = "DoubleFilterInput")]
pub struct DoubleFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<f64>,
    pub not_equal_to: Option<f64>,
    pub not_equal_to_all: Option<Vec<f64>>,
    pub not_equal_to_any: Option<Vec<f64>>,
    pub distinct_from: Option<f64>,
    pub distinct_from_all: Option<Vec<f64>>,
    pub distinct_from_any: Option<Vec<f64>>,
    pub not_distinct_from: Option<f64>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<f64>>,
    pub not_in: Option<Vec<f64>>,
    pub less_than: Option<f64>,
    pub less_than_or_equal_to: Option<f64>,
    pub greater_than: Option<f64>,
    pub greater_than_or_equal_to: Option<f64>,
}

impl DoubleFilter {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "matches Kotlin Double.toFloat()"
    )]
    #[must_use]
    pub fn to_float_filter(&self) -> FloatFilter {
        let map_vec = |items: &Option<Vec<f64>>| {
            items
                .as_ref()
                .map(|list| list.iter().map(|&value| value as f32).collect())
        };
        FloatFilter {
            is_null: self.is_null,
            equal_to: self.equal_to.map(|value| value as f32),
            not_equal_to: self.not_equal_to.map(|value| value as f32),
            not_equal_to_all: map_vec(&self.not_equal_to_all),
            not_equal_to_any: map_vec(&self.not_equal_to_any),
            distinct_from: self.distinct_from.map(|value| value as f32),
            distinct_from_all: map_vec(&self.distinct_from_all),
            distinct_from_any: map_vec(&self.distinct_from_any),
            not_distinct_from: self.not_distinct_from.map(|value| value as f32),
            r#in: map_vec(&self.r#in),
            not_in: map_vec(&self.not_in),
            less_than: self.less_than.map(|value| value as f32),
            less_than_or_equal_to: self.less_than_or_equal_to.map(|value| value as f32),
            greater_than: self.greater_than.map(|value| value as f32),
            greater_than_or_equal_to: self.greater_than_or_equal_to.map(|value| value as f32),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "ContentWarningFilterInput")]
pub struct ContentWarningFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<ContentWarning>,
    pub not_equal_to: Option<ContentWarning>,
    pub not_equal_to_all: Option<Vec<ContentWarning>>,
    pub not_equal_to_any: Option<Vec<ContentWarning>>,
    pub distinct_from: Option<ContentWarning>,
    pub distinct_from_all: Option<Vec<ContentWarning>>,
    pub distinct_from_any: Option<Vec<ContentWarning>>,
    pub not_distinct_from: Option<ContentWarning>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<ContentWarning>>,
    pub not_in: Option<Vec<ContentWarning>>,
    pub less_than: Option<ContentWarning>,
    pub less_than_or_equal_to: Option<ContentWarning>,
    pub greater_than: Option<ContentWarning>,
    pub greater_than_or_equal_to: Option<ContentWarning>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "PermissionsFilterInput")]
pub struct PermissionsFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<UserPermission>,
    pub not_equal_to: Option<UserPermission>,
    pub not_equal_to_all: Option<Vec<UserPermission>>,
    pub not_equal_to_any: Option<Vec<UserPermission>>,
    pub distinct_from: Option<UserPermission>,
    pub distinct_from_all: Option<Vec<UserPermission>>,
    pub distinct_from_any: Option<Vec<UserPermission>>,
    pub not_distinct_from: Option<UserPermission>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<UserPermission>>,
    pub not_in: Option<Vec<UserPermission>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "StringFilterInput")]
pub struct StringFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<String>,
    pub not_equal_to: Option<String>,
    pub not_equal_to_all: Option<Vec<String>>,
    pub not_equal_to_any: Option<Vec<String>>,
    pub distinct_from: Option<String>,
    pub distinct_from_all: Option<Vec<String>>,
    pub distinct_from_any: Option<Vec<String>>,
    pub not_distinct_from: Option<String>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<String>>,
    pub not_in: Option<Vec<String>>,
    pub less_than: Option<String>,
    pub less_than_or_equal_to: Option<String>,
    pub greater_than: Option<String>,
    pub greater_than_or_equal_to: Option<String>,
    pub includes: Option<String>,
    pub includes_all: Option<Vec<String>>,
    pub includes_any: Option<Vec<String>>,
    pub not_includes: Option<String>,
    pub not_includes_all: Option<Vec<String>>,
    pub not_includes_any: Option<Vec<String>>,
    pub includes_insensitive: Option<String>,
    pub includes_insensitive_all: Option<Vec<String>>,
    pub includes_insensitive_any: Option<Vec<String>>,
    pub not_includes_insensitive: Option<String>,
    pub not_includes_insensitive_all: Option<Vec<String>>,
    pub not_includes_insensitive_any: Option<Vec<String>>,
    pub starts_with: Option<String>,
    pub starts_with_all: Option<Vec<String>>,
    pub starts_with_any: Option<Vec<String>>,
    pub not_starts_with: Option<String>,
    pub not_starts_with_all: Option<Vec<String>>,
    pub not_starts_with_any: Option<Vec<String>>,
    pub starts_with_insensitive: Option<String>,
    pub starts_with_insensitive_all: Option<Vec<String>>,
    pub starts_with_insensitive_any: Option<Vec<String>>,
    pub not_starts_with_insensitive: Option<String>,
    pub not_starts_with_insensitive_all: Option<Vec<String>>,
    pub not_starts_with_insensitive_any: Option<Vec<String>>,
    pub ends_with: Option<String>,
    pub ends_with_all: Option<Vec<String>>,
    pub ends_with_any: Option<Vec<String>>,
    pub not_ends_with: Option<String>,
    pub not_ends_with_all: Option<Vec<String>>,
    pub not_ends_with_any: Option<Vec<String>>,
    pub ends_with_insensitive: Option<String>,
    pub ends_with_insensitive_all: Option<Vec<String>>,
    pub ends_with_insensitive_any: Option<Vec<String>>,
    pub not_ends_with_insensitive: Option<String>,
    pub not_ends_with_insensitive_all: Option<Vec<String>>,
    pub not_ends_with_insensitive_any: Option<Vec<String>>,
    pub like: Option<String>,
    pub like_all: Option<Vec<String>>,
    pub like_any: Option<Vec<String>>,
    pub not_like: Option<String>,
    pub not_like_all: Option<Vec<String>>,
    pub not_like_any: Option<Vec<String>>,
    pub like_insensitive: Option<String>,
    pub like_insensitive_all: Option<Vec<String>>,
    pub like_insensitive_any: Option<Vec<String>>,
    pub not_like_insensitive: Option<String>,
    pub not_like_insensitive_all: Option<Vec<String>>,
    pub not_like_insensitive_any: Option<Vec<String>>,
    pub distinct_from_insensitive: Option<String>,
    pub distinct_from_insensitive_all: Option<Vec<String>>,
    pub distinct_from_insensitive_any: Option<Vec<String>>,
    pub not_distinct_from_insensitive: Option<String>,
    pub in_insensitive: Option<Vec<String>>,
    pub not_in_insensitive: Option<Vec<String>>,
    pub less_than_insensitive: Option<String>,
    pub less_than_or_equal_to_insensitive: Option<String>,
    pub greater_than_insensitive: Option<String>,
    pub greater_than_or_equal_to_insensitive: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
pub struct StringListFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<String>,
    pub not_equal_to: Option<String>,
    pub not_equal_to_all: Option<Vec<String>>,
    pub not_equal_to_any: Option<Vec<String>>,
    pub distinct_from: Option<String>,
    pub distinct_from_all: Option<Vec<String>>,
    pub distinct_from_any: Option<Vec<String>>,
    pub not_distinct_from: Option<String>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<String>>,
    pub not_in: Option<Vec<String>>,
    pub has_any: Option<Vec<String>>,
    pub has_all: Option<Vec<String>>,
    pub has_none: Option<Vec<String>>,
    pub has_any_insensitive: Option<Vec<String>>,
    pub has_all_insensitive: Option<Vec<String>>,
    pub has_none_insensitive: Option<Vec<String>>,
}

struct SqlAnd {
    current: Option<SqlFragment>,
}

impl SqlAnd {
    const fn new() -> Self {
        Self { current: None }
    }

    fn push(&mut self, fragment: SqlFragment) {
        self.current = Some(match self.current.take() {
            Some(prev) => prev.and(fragment),
            None => fragment,
        });
    }

    fn push_opt<T>(&mut self, value: Option<&T>, build: impl FnOnce(&T) -> SqlFragment) {
        if let Some(value) = value {
            self.push(build(value));
        }
    }

    fn push_all<T>(&mut self, values: Option<&[T]>, build: impl Fn(&T) -> SqlFragment) {
        if let Some(values) = values {
            for value in values {
                self.push(build(value));
            }
        }
    }

    fn push_any<T>(&mut self, values: Option<&[T]>, build: impl Fn(&T) -> SqlFragment) {
        if let Some(values) = values {
            let fragments: Vec<SqlFragment> = values.iter().map(build).collect();
            if let Some(combined) = SqlFragment::or_all(fragments) {
                self.push(combined);
            }
        }
    }

    fn push_triple<T>(
        &mut self,
        single: Option<&T>,
        all: Option<&[T]>,
        any: Option<&[T]>,
        build: impl Fn(&T) -> SqlFragment,
    ) {
        self.push_opt(single, &build);
        self.push_all(all, &build);
        self.push_any(any, &build);
    }

    fn push_not_triple<T>(
        &mut self,
        single: Option<&T>,
        all: Option<&[T]>,
        any: Option<&[T]>,
        build: impl Fn(&T) -> SqlFragment,
    ) {
        self.push_opt(single, &build);
        self.push_any(all, &build);
        self.push_all(any, &build);
    }

    fn finish(self) -> Option<SqlFragment> {
        self.current
    }
}

fn in_list_fragment<T>(
    expr: &str,
    values: &[T],
    negated: bool,
    to_sql: impl Fn(&T) -> SqlValue,
) -> Option<SqlFragment> {
    if values.is_empty() {
        return None;
    }
    let placeholders = vec!["?"; values.len()].join(", ");
    let op = if negated { "NOT IN" } else { "IN" };
    let params = values.iter().map(to_sql).collect();
    Some(SqlFragment::new(
        format!("{expr} {op} ({placeholders})"),
        params,
    ))
}

struct ScalarParts<'a, T> {
    is_null: Option<bool>,
    equal_to: Option<&'a T>,
    not_equal_to: Option<&'a T>,
    not_equal_to_all: Option<&'a [T]>,
    not_equal_to_any: Option<&'a [T]>,
    distinct_from: Option<&'a T>,
    distinct_from_all: Option<&'a [T]>,
    distinct_from_any: Option<&'a [T]>,
    not_distinct_from: Option<&'a T>,
    r#in: Option<&'a [T]>,
    not_in: Option<&'a [T]>,
}

struct CompareParts<'a, T> {
    scalar: ScalarParts<'a, T>,
    less_than: Option<&'a T>,
    less_than_or_equal_to: Option<&'a T>,
    greater_than: Option<&'a T>,
    greater_than_or_equal_to: Option<&'a T>,
}

fn apply_scalar<T>(
    and: &mut SqlAnd,
    column: &str,
    parts: &ScalarParts<'_, T>,
    to_sql: &impl Fn(&T) -> SqlValue,
) {
    if let Some(is_null) = parts.is_null {
        let sql = if is_null {
            format!("{column} IS NULL")
        } else {
            format!("{column} IS NOT NULL")
        };
        and.push(SqlFragment::new(sql, Vec::new()));
    }
    and.push_opt(parts.equal_to, |v| {
        SqlFragment::new(format!("{column} = ?"), vec![to_sql(v)])
    });
    and.push_not_triple(
        parts.not_equal_to,
        parts.not_equal_to_all,
        parts.not_equal_to_any,
        |v| SqlFragment::new(format!("{column} != ?"), vec![to_sql(v)]),
    );
    and.push_triple(
        parts.distinct_from,
        parts.distinct_from_all,
        parts.distinct_from_any,
        |v| SqlFragment::new(format!("{column} IS NOT ?"), vec![to_sql(v)]),
    );
    and.push_opt(parts.not_distinct_from, |v| {
        SqlFragment::new(format!("{column} IS ?"), vec![to_sql(v)])
    });
    if let Some(values) = parts.r#in
        && let Some(fragment) = in_list_fragment(column, values, false, to_sql)
    {
        and.push(fragment);
    }
    if let Some(values) = parts.not_in
        && let Some(fragment) = in_list_fragment(column, values, true, to_sql)
    {
        and.push(fragment);
    }
}

fn apply_compare<T>(
    column: &str,
    parts: &CompareParts<'_, T>,
    to_sql: impl Fn(&T) -> SqlValue,
) -> Option<SqlFragment> {
    let mut and = SqlAnd::new();
    and.push_opt(parts.less_than, |v| {
        SqlFragment::new(format!("{column} < ?"), vec![to_sql(v)])
    });
    and.push_opt(parts.less_than_or_equal_to, |v| {
        SqlFragment::new(format!("{column} <= ?"), vec![to_sql(v)])
    });
    and.push_opt(parts.greater_than, |v| {
        SqlFragment::new(format!("{column} > ?"), vec![to_sql(v)])
    });
    and.push_opt(parts.greater_than_or_equal_to, |v| {
        SqlFragment::new(format!("{column} >= ?"), vec![to_sql(v)])
    });
    apply_scalar(&mut and, column, &parts.scalar, &to_sql);
    and.finish()
}

macro_rules! impl_compare_parts {
    ($filter:expr) => {
        CompareParts {
            scalar: ScalarParts {
                is_null: $filter.is_null,
                equal_to: $filter.equal_to.as_ref(),
                not_equal_to: $filter.not_equal_to.as_ref(),
                not_equal_to_all: $filter.not_equal_to_all.as_deref(),
                not_equal_to_any: $filter.not_equal_to_any.as_deref(),
                distinct_from: $filter.distinct_from.as_ref(),
                distinct_from_all: $filter.distinct_from_all.as_deref(),
                distinct_from_any: $filter.distinct_from_any.as_deref(),
                not_distinct_from: $filter.not_distinct_from.as_ref(),
                r#in: $filter.r#in.as_deref(),
                not_in: $filter.not_in.as_deref(),
            },
            less_than: $filter.less_than.as_ref(),
            less_than_or_equal_to: $filter.less_than_or_equal_to.as_ref(),
            greater_than: $filter.greater_than.as_ref(),
            greater_than_or_equal_to: $filter.greater_than_or_equal_to.as_ref(),
        }
    };
}

#[must_use]
pub fn int_filter_to_sql(column: &str, filter: &IntFilter) -> Option<SqlFragment> {
    apply_compare(column, &impl_compare_parts!(filter), |&v| {
        SqlValue::Integer(i64::from(v))
    })
}

#[must_use]
pub fn long_filter_to_sql(column: &str, filter: &LongFilter) -> Option<SqlFragment> {
    apply_compare(column, &impl_compare_parts!(filter), |v| {
        SqlValue::Integer(v.value())
    })
}

#[must_use]
pub fn boolean_filter_to_sql(column: &str, filter: &BooleanFilter) -> Option<SqlFragment> {
    apply_compare(column, &impl_compare_parts!(filter), |&v| {
        SqlValue::Integer(i64::from(v))
    })
}

#[must_use]
pub fn float_filter_to_sql(column: &str, filter: &FloatFilter) -> Option<SqlFragment> {
    apply_compare(column, &impl_compare_parts!(filter), |&v| {
        SqlValue::Real(f64::from(v))
    })
}

#[must_use]
pub fn double_filter_to_sql(column: &str, filter: &DoubleFilter) -> Option<SqlFragment> {
    apply_compare(column, &impl_compare_parts!(filter), |&v| SqlValue::Real(v))
}

#[must_use]
pub fn content_warning_filter_to_sql(
    column: &str,
    filter: &ContentWarningFilter,
) -> Option<SqlFragment> {
    apply_compare(column, &impl_compare_parts!(filter), |&v| {
        SqlValue::Integer(i64::from(v.ordinal()))
    })
}

#[must_use]
pub fn permissions_filter_to_sql(column: &str, filter: &PermissionsFilter) -> Option<SqlFragment> {
    let mut and = SqlAnd::new();
    let parts = ScalarParts {
        is_null: filter.is_null,
        equal_to: filter.equal_to.as_ref(),
        not_equal_to: filter.not_equal_to.as_ref(),
        not_equal_to_all: filter.not_equal_to_all.as_deref(),
        not_equal_to_any: filter.not_equal_to_any.as_deref(),
        distinct_from: filter.distinct_from.as_ref(),
        distinct_from_all: filter.distinct_from_all.as_deref(),
        distinct_from_any: filter.distinct_from_any.as_deref(),
        not_distinct_from: filter.not_distinct_from.as_ref(),
        r#in: filter.r#in.as_deref(),
        not_in: filter.not_in.as_deref(),
    };
    apply_scalar(&mut and, column, &parts, &|&v| {
        SqlValue::Text(v.as_str().to_owned())
    });
    and.finish()
}

fn apply_string_patterns(and: &mut SqlAnd, column: &str, filter: &StringFilter) {
    let like = |pattern: String| {
        SqlFragment::new(
            format!("{column} GLOB ?"),
            vec![SqlValue::Text(like_to_glob(&pattern))],
        )
    };
    let not_like = |pattern: String| {
        SqlFragment::new(
            format!("{column} NOT GLOB ?"),
            vec![SqlValue::Text(like_to_glob(&pattern))],
        )
    };
    let ci_like = |pattern: String| {
        SqlFragment::new(
            format!("{column} LIKE ? ESCAPE '\\'"),
            vec![SqlValue::Text(pattern.to_uppercase())],
        )
    };
    let ci_not_like = |pattern: String| {
        SqlFragment::new(
            format!("{column} NOT LIKE ? ESCAPE '\\'"),
            vec![SqlValue::Text(pattern.to_uppercase())],
        )
    };

    and.push_triple(
        filter.includes.as_ref(),
        filter.includes_all.as_deref(),
        filter.includes_any.as_deref(),
        |v| like(format!("%{v}%")),
    );
    and.push_not_triple(
        filter.not_includes.as_ref(),
        filter.not_includes_all.as_deref(),
        filter.not_includes_any.as_deref(),
        |v| not_like(format!("%{v}%")),
    );
    and.push_triple(
        filter.includes_insensitive.as_ref(),
        filter.includes_insensitive_all.as_deref(),
        filter.includes_insensitive_any.as_deref(),
        |v| ci_like(format!("%{v}%")),
    );
    and.push_not_triple(
        filter.not_includes_insensitive.as_ref(),
        filter.not_includes_insensitive_all.as_deref(),
        filter.not_includes_insensitive_any.as_deref(),
        |v| ci_not_like(format!("%{v}%")),
    );
    and.push_triple(
        filter.starts_with.as_ref(),
        filter.starts_with_all.as_deref(),
        filter.starts_with_any.as_deref(),
        |v| like(format!("{v}%")),
    );
    and.push_not_triple(
        filter.not_starts_with.as_ref(),
        filter.not_starts_with_all.as_deref(),
        filter.not_starts_with_any.as_deref(),
        |v| not_like(format!("{v}%")),
    );
    and.push_triple(
        filter.starts_with_insensitive.as_ref(),
        filter.starts_with_insensitive_all.as_deref(),
        filter.starts_with_insensitive_any.as_deref(),
        |v| ci_like(format!("{v}%")),
    );
    and.push_not_triple(
        filter.not_starts_with_insensitive.as_ref(),
        filter.not_starts_with_insensitive_all.as_deref(),
        filter.not_starts_with_insensitive_any.as_deref(),
        |v| ci_not_like(format!("{v}%")),
    );
}

fn apply_string_patterns_tail(and: &mut SqlAnd, column: &str, filter: &StringFilter) {
    let like = |pattern: String| {
        SqlFragment::new(
            format!("{column} GLOB ?"),
            vec![SqlValue::Text(like_to_glob(&pattern))],
        )
    };
    let not_like = |pattern: String| {
        SqlFragment::new(
            format!("{column} NOT GLOB ?"),
            vec![SqlValue::Text(like_to_glob(&pattern))],
        )
    };
    let ci_like = |pattern: String| {
        SqlFragment::new(
            format!("{column} LIKE ? ESCAPE '\\'"),
            vec![SqlValue::Text(pattern.to_uppercase())],
        )
    };
    let ci_not_like = |pattern: String| {
        SqlFragment::new(
            format!("{column} NOT LIKE ? ESCAPE '\\'"),
            vec![SqlValue::Text(pattern.to_uppercase())],
        )
    };

    and.push_triple(
        filter.ends_with.as_ref(),
        filter.ends_with_all.as_deref(),
        filter.ends_with_any.as_deref(),
        |v| like(format!("%{v}")),
    );
    and.push_not_triple(
        filter.not_ends_with.as_ref(),
        filter.not_ends_with_all.as_deref(),
        filter.not_ends_with_any.as_deref(),
        |v| not_like(format!("%{v}")),
    );
    and.push_triple(
        filter.ends_with_insensitive.as_ref(),
        filter.ends_with_insensitive_all.as_deref(),
        filter.ends_with_insensitive_any.as_deref(),
        |v| ci_like(format!("%{v}")),
    );
    and.push_not_triple(
        filter.not_ends_with_insensitive.as_ref(),
        filter.not_ends_with_insensitive_all.as_deref(),
        filter.not_ends_with_insensitive_any.as_deref(),
        |v| ci_not_like(format!("%{v}")),
    );
    and.push_triple(
        filter.like.as_ref(),
        filter.like_all.as_deref(),
        filter.like_any.as_deref(),
        |v| like(v.clone()),
    );
    and.push_not_triple(
        filter.not_like.as_ref(),
        filter.not_like_all.as_deref(),
        filter.not_like_any.as_deref(),
        |v| not_like(v.clone()),
    );
    and.push_triple(
        filter.like_insensitive.as_ref(),
        filter.like_insensitive_all.as_deref(),
        filter.like_insensitive_any.as_deref(),
        |v| ci_like(v.clone()),
    );
    and.push_not_triple(
        filter.not_like_insensitive.as_ref(),
        filter.not_like_insensitive_all.as_deref(),
        filter.not_like_insensitive_any.as_deref(),
        |v| ci_not_like(v.clone()),
    );
}

fn apply_string_insensitive_compare(and: &mut SqlAnd, column: &str, filter: &StringFilter) {
    and.push_triple(
        filter.distinct_from_insensitive.as_ref(),
        filter.distinct_from_insensitive_all.as_deref(),
        filter.distinct_from_insensitive_any.as_deref(),
        |v| {
            SqlFragment::new(
                format!("UPPER({column}) IS NOT ?"),
                vec![SqlValue::Text(v.to_uppercase())],
            )
        },
    );
    and.push_opt(filter.not_distinct_from_insensitive.as_ref(), |v| {
        SqlFragment::new(
            format!("UPPER({column}) IS ?"),
            vec![SqlValue::Text(v.to_uppercase())],
        )
    });
    if let Some(values) = filter.in_insensitive.as_deref()
        && let Some(fragment) = in_list_fragment(&format!("UPPER({column})"), values, false, |v| {
            SqlValue::Text(v.to_uppercase())
        })
    {
        and.push(fragment);
    }
    if let Some(values) = filter.not_in_insensitive.as_deref()
        && let Some(fragment) = in_list_fragment(&format!("UPPER({column})"), values, true, |v| {
            SqlValue::Text(v.to_uppercase())
        })
    {
        and.push(fragment);
    }
    and.push_opt(filter.less_than_insensitive.as_ref(), |v| {
        SqlFragment::new(
            format!("UPPER({column}) < ?"),
            vec![SqlValue::Text(v.to_uppercase())],
        )
    });
    and.push_opt(filter.less_than_or_equal_to_insensitive.as_ref(), |v| {
        SqlFragment::new(
            format!("UPPER({column}) <= ?"),
            vec![SqlValue::Text(v.to_uppercase())],
        )
    });
    and.push_opt(filter.greater_than_insensitive.as_ref(), |v| {
        SqlFragment::new(
            format!("UPPER({column}) > ?"),
            vec![SqlValue::Text(v.to_uppercase())],
        )
    });
    and.push_opt(filter.greater_than_or_equal_to_insensitive.as_ref(), |v| {
        SqlFragment::new(
            format!("UPPER({column}) >= ?"),
            vec![SqlValue::Text(v.to_uppercase())],
        )
    });
}

fn excludes_zero(
    equal: Option<i64>,
    not_equal: Option<i64>,
    greater: Option<i64>,
    greater_or_equal: Option<i64>,
    less: Option<i64>,
    less_or_equal: Option<i64>,
) -> bool {
    equal.is_some_and(|n| n != 0)
        || not_equal == Some(0)
        || greater.is_some_and(|n| n >= 0)
        || greater_or_equal.is_some_and(|n| n > 0)
        || less.is_some_and(|n| n <= 0)
        || less_or_equal.is_some_and(|n| n < 0)
}

macro_rules! zero_default_filter {
    ($ty:ty, $integer:expr) => {
        impl $ty {
            pub(crate) fn excludes_zero(&self) -> bool {
                excludes_zero(
                    self.equal_to.map($integer),
                    self.not_equal_to.map($integer),
                    self.greater_than.map($integer),
                    self.greater_than_or_equal_to.map($integer),
                    self.less_than.map($integer),
                    self.less_than_or_equal_to.map($integer),
                ) || self.r#in.as_ref().is_some_and(|items| {
                    !items.is_empty() && items.iter().copied().all(|v| ($integer)(v) != 0)
                }) || self
                    .not_in
                    .as_ref()
                    .is_some_and(|items| items.iter().copied().any(|v| ($integer)(v) == 0))
            }
        }
    };
}

zero_default_filter!(BooleanFilter, i64::from);
zero_default_filter!(IntFilter, i64::from);
zero_default_filter!(LongFilter, |v: LongString| v.value());

macro_rules! user_column {
    ($column:literal, $has_user_row:expr) => {
        if $has_user_row {
            $column
        } else {
            concat!("COALESCE(", $column, ", 0)")
        }
    };
}

pub(crate) use user_column;

#[must_use]
pub fn string_filter_to_sql(column: &str, filter: &StringFilter) -> Option<SqlFragment> {
    let mut and = SqlAnd::new();
    let base = apply_compare(column, &impl_compare_parts!(filter), |v| {
        SqlValue::Text(v.clone())
    });
    if let Some(fragment) = base {
        and.push(fragment);
    }
    apply_string_patterns(&mut and, column, filter);
    apply_string_patterns_tail(&mut and, column, filter);
    apply_string_insensitive_compare(&mut and, column, filter);
    and.finish()
}

#[must_use]
pub fn like_to_glob(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '%' => out.push('*'),
            '_' => out.push('?'),
            '\\' => match chars.next() {
                Some(e) => push_glob_literal(&mut out, e),
                None => out.push('\\'),
            },
            other => push_glob_literal(&mut out, other),
        }
    }
    out
}

fn push_glob_literal(out: &mut String, c: char) {
    match c {
        '*' | '?' | '[' => {
            out.push('[');
            out.push(c);
            out.push(']');
        }
        other => out.push(other),
    }
}
