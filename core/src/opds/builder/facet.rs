use std::collections::BTreeMap;

use crate::db::Connection;

use crate::opds::builder::tr;
use crate::opds::dto::{OpdsFacet, OpdsMangaFilter, PrimaryFilterType};
use crate::opds::error::OpdsResult;
use crate::opds::locale::Locale;
use crate::opds::repository::manga::get_library_filter_counts;
use crate::opds::repository::navigation::{
    STATUS_TITLE_KEYS, get_categories, get_content_languages, get_genres, get_library_sources,
    get_status_counts,
};

fn facet(
    group: &str,
    title: String,
    href: String,
    is_active: bool,
    count: Option<i64>,
) -> OpdsFacet {
    OpdsFacet {
        group: group.to_owned(),
        title,
        href,
        is_active,
        count,
    }
}

pub fn source_sort_facets(
    base: &str,
    locale: &Locale,
    current_sort: &str,
) -> OpdsResult<Vec<OpdsFacet>> {
    let group = tr("opds_facetgroup_sort_order", locale)?;
    let tag = locale.language_tag();
    let mut facets = Vec::new();
    for (sort, key) in [
        ("popular", "opds_facet_sort_popular"),
        ("latest", "opds_facet_sort_latest"),
    ] {
        facets.push(facet(
            &group,
            tr(key, locale)?,
            format!("{base}?sort={sort}&lang={tag}"),
            current_sort == sort,
            None,
        ));
    }
    Ok(facets)
}

pub fn chapter_facets(
    base: &str,
    locale: &Locale,
    current_sort: &str,
    current_filter: &str,
    counts: &BTreeMap<String, i64>,
) -> OpdsResult<Vec<OpdsFacet>> {
    let sort_group = tr("opds_facetgroup_sort_order", locale)?;
    let filter_group = tr("opds_facetgroup_filter_read_status", locale)?;
    let tag = locale.language_tag();
    let mut facets = Vec::new();
    for (sort, key) in [
        ("number_asc", "opds_facet_sort_oldest_first"),
        ("number_desc", "opds_facet_sort_newest_first"),
        ("date_asc", "opds_facet_sort_date_asc"),
        ("date_desc", "opds_facet_sort_date_desc"),
    ] {
        facets.push(facet(
            &sort_group,
            tr(key, locale)?,
            format!("{base}?sort={sort}&filter={current_filter}&lang={tag}"),
            current_sort == sort,
            None,
        ));
    }
    for (filter, key) in [
        ("all", "opds_facet_filter_all_chapters"),
        ("unread", "opds_facet_filter_unread_only"),
        ("read", "opds_facet_filter_read_only"),
    ] {
        facets.push(facet(
            &filter_group,
            tr(key, locale)?,
            format!("{base}?filter={filter}&sort={current_sort}&lang={tag}"),
            current_filter == filter,
            counts.get(filter).copied(),
        ));
    }
    Ok(facets)
}

struct FacetCtx<'a> {
    base: &'a str,
    locale: &'a Locale,
    criteria: &'a OpdsMangaFilter,
    sort: &'a str,
    filter: &'a str,
}

fn cross_url(ctx: &FacetCtx<'_>, filters: &OpdsMangaFilter, sort: &str, filter: &str) -> String {
    let parts = [
        filters.to_cross_filter_query_parameters(),
        format!("sort={sort}"),
        format!("filter={filter}"),
        format!("lang={}", ctx.locale.language_tag()),
    ];
    let query: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    format!("{}/library/series?{}", ctx.base, query.join("&"))
}

fn sort_facets(ctx: &FacetCtx<'_>) -> OpdsResult<Vec<OpdsFacet>> {
    let group = tr("opds_facetgroup_sort_order", ctx.locale)?;
    let mut facets = Vec::new();
    for (sort, key) in [
        ("alpha_asc", "opds_facet_sort_alpha_asc"),
        ("alpha_desc", "opds_facet_sort_alpha_desc"),
        ("last_read_desc", "opds_facet_sort_last_read_desc"),
        ("latest_chapter_desc", "opds_facet_sort_latest_chapter_desc"),
        ("date_added_desc", "opds_facet_sort_date_added_desc"),
        ("unread_desc", "opds_facet_sort_unread_desc"),
    ] {
        facets.push(facet(
            &group,
            tr(key, ctx.locale)?,
            cross_url(ctx, ctx.criteria, sort, ctx.filter),
            ctx.sort == sort,
            None,
        ));
    }
    Ok(facets)
}

fn content_filter_facets(
    ctx: &FacetCtx<'_>,
    counts: &BTreeMap<String, i64>,
) -> OpdsResult<Vec<OpdsFacet>> {
    let group = tr("opds_facetgroup_filter_content", ctx.locale)?;
    let mut facets = Vec::new();
    for (filter, key) in [
        ("all", "opds_facet_filter_all"),
        ("unread", "opds_facet_filter_unread_only"),
        ("downloaded", "opds_facet_filter_downloaded"),
        ("ongoing", "opds_facet_filter_ongoing"),
        ("completed", "opds_facet_filter_completed"),
    ] {
        facets.push(facet(
            &group,
            tr(key, ctx.locale)?,
            cross_url(ctx, ctx.criteria, ctx.sort, filter),
            ctx.filter == filter,
            counts.get(filter).copied(),
        ));
    }
    Ok(facets)
}

struct CrossFilter {
    key: &'static str,
    group_key: &'static str,
    clear_key: &'static str,
    active: Option<String>,
    values: Vec<(String, String, Option<i64>)>,
}

fn push_cross_filter(
    out: &mut Vec<OpdsFacet>,
    ctx: &FacetCtx<'_>,
    cross: CrossFilter,
) -> OpdsResult<()> {
    let group = tr(cross.group_key, ctx.locale)?;
    out.push(facet(
        &group,
        tr(cross.clear_key, ctx.locale)?,
        cross_url(ctx, &ctx.criteria.without(cross.key), ctx.sort, ctx.filter),
        cross.active.is_none(),
        None,
    ));
    for (value, title, count) in cross.values {
        let is_active = cross.active.as_deref() == Some(value.as_str());
        out.push(facet(
            &group,
            title,
            cross_url(
                ctx,
                &ctx.criteria.with(cross.key, &value),
                ctx.sort,
                ctx.filter,
            ),
            is_active,
            count,
        ));
    }
    Ok(())
}

async fn cross_filters(
    conn: &Connection,
    user_id: i64,
    ctx: &FacetCtx<'_>,
) -> OpdsResult<Vec<CrossFilter>> {
    let criteria = ctx.criteria;
    let mut filters = Vec::new();
    let primary = &criteria.primary_filter;
    if *primary != PrimaryFilterType::Source {
        let (sources, _) = get_library_sources(conn, user_id, None, criteria).await?;
        filters.push(CrossFilter {
            key: "source_id",
            group_key: "opds_facetgroup_filter_source",
            clear_key: "opds_facet_all_sources",
            active: criteria.source_id.map(|value| value.to_string()),
            values: sources
                .into_iter()
                .map(|source| (source.id.to_string(), source.name, source.manga_count))
                .collect(),
        });
    }
    if *primary != PrimaryFilterType::Category {
        let (categories, _) = get_categories(conn, user_id, None, criteria).await?;
        filters.push(CrossFilter {
            key: "category_id",
            group_key: "opds_facetgroup_filter_category",
            clear_key: "opds_facet_all_categories",
            active: criteria.category_id.map(|value| value.to_string()),
            values: categories
                .into_iter()
                .map(|category| {
                    (
                        category.id.to_string(),
                        category.name,
                        Some(category.manga_count),
                    )
                })
                .collect(),
        });
    }
    if *primary != PrimaryFilterType::Status {
        let counts = get_status_counts(conn, user_id, criteria).await?;
        let mut values = Vec::new();
        for (id, key) in STATUS_TITLE_KEYS {
            values.push((
                id.to_string(),
                tr(key, ctx.locale)?,
                Some(counts.get(&id).copied().unwrap_or(0)),
            ));
        }
        filters.push(CrossFilter {
            key: "status_id",
            group_key: "opds_facetgroup_filter_status",
            clear_key: "opds_facet_all_statuses",
            active: criteria.status_id.map(|value| value.to_string()),
            values,
        });
    }
    if *primary != PrimaryFilterType::Language {
        let (languages, _) = get_content_languages(conn, user_id, None, criteria).await?;
        filters.push(CrossFilter {
            key: "lang_code",
            group_key: "opds_facetgroup_filter_language",
            clear_key: "opds_facet_all_languages",
            active: criteria.lang_code.clone(),
            values: languages
                .into_iter()
                .map(|language| (language.id, language.title, Some(language.manga_count)))
                .collect(),
        });
    }
    if *primary != PrimaryFilterType::Genre {
        let (genres, _) = get_genres(conn, user_id, None, criteria).await?;
        filters.push(CrossFilter {
            key: "genre",
            group_key: "opds_facetgroup_filter_genre",
            clear_key: "opds_facet_all_genres",
            active: criteria.genre.clone(),
            values: genres
                .into_iter()
                .map(|genre| (genre.title.clone(), genre.title, Some(genre.manga_count)))
                .collect(),
        });
    }
    Ok(filters)
}

pub async fn library_facets(
    conn: &Connection,
    user_id: i64,
    base: &str,
    locale: &Locale,
    criteria: &OpdsMangaFilter,
) -> OpdsResult<Vec<OpdsFacet>> {
    let ctx = FacetCtx {
        base,
        locale,
        criteria,
        sort: criteria.sort.as_deref().unwrap_or("alpha_asc"),
        filter: criteria.filter.as_deref().unwrap_or("all"),
    };
    let counts = get_library_filter_counts(conn, user_id, criteria).await?;
    let mut facets = sort_facets(&ctx)?;
    facets.extend(content_filter_facets(&ctx, &counts)?);
    for cross in cross_filters(conn, user_id, &ctx).await? {
        push_cross_filter(&mut facets, &ctx, cross)?;
    }
    Ok(facets)
}
