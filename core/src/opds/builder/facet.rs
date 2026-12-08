use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::db::Connection;

use crate::opds::builder::tr_bundle;
use crate::opds::dto::{OpdsFacet, OpdsMangaFilter, PrimaryFilterType};
use crate::opds::error::OpdsResult;
use crate::opds::i18n::Bundle;
use crate::opds::repository::manga::get_library_filter_counts;
use crate::opds::repository::navigation::{
    STATUS_TITLE_KEYS, get_categories, get_content_languages, get_genres, get_library_sources,
    get_status_counts,
};
use crate::opds::strings::encode_for_opds_url;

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
    lang_tag: &str,
    bundle: &Bundle,
    current_sort: &str,
) -> OpdsResult<Vec<OpdsFacet>> {
    let group = tr_bundle(bundle, "opds_facetgroup_sort_order")?;
    let mut facets = Vec::with_capacity(2);
    for (sort, key) in [
        ("popular", "opds_facet_sort_popular"),
        ("latest", "opds_facet_sort_latest"),
    ] {
        facets.push(facet(
            &group,
            tr_bundle(bundle, key)?,
            format!("{base}?sort={sort}&lang={lang_tag}"),
            current_sort == sort,
            None,
        ));
    }
    Ok(facets)
}

pub fn chapter_facets(
    base: &str,
    lang_tag: &str,
    bundle: &Bundle,
    current_sort: &str,
    current_filter: &str,
    counts: &BTreeMap<String, i64>,
) -> OpdsResult<Vec<OpdsFacet>> {
    let sort_group = tr_bundle(bundle, "opds_facetgroup_sort_order")?;
    let filter_group = tr_bundle(bundle, "opds_facetgroup_filter_read_status")?;
    let mut facets = Vec::with_capacity(7);
    for (sort, key) in [
        ("number_asc", "opds_facet_sort_oldest_first"),
        ("number_desc", "opds_facet_sort_newest_first"),
        ("date_asc", "opds_facet_sort_date_asc"),
        ("date_desc", "opds_facet_sort_date_desc"),
    ] {
        facets.push(facet(
            &sort_group,
            tr_bundle(bundle, key)?,
            format!("{base}?sort={sort}&filter={current_filter}&lang={lang_tag}"),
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
            tr_bundle(bundle, key)?,
            format!("{base}?filter={filter}&sort={current_sort}&lang={lang_tag}"),
            current_filter == filter,
            counts.get(filter).copied(),
        ));
    }
    Ok(facets)
}

struct FacetCtx<'a> {
    base: &'a str,
    lang_tag: &'a str,
    bundle: &'a Bundle,
    criteria: &'a OpdsMangaFilter,
    sort: &'a str,
    filter: &'a str,
}

fn push_query_param(out: &mut String, has_param: &mut bool, key: &str, value: &str) {
    if *has_param {
        out.push('&');
    }
    out.push_str(key);
    out.push('=');
    out.push_str(value);
    *has_param = true;
}

fn push_query_display(
    out: &mut String,
    has_param: &mut bool,
    key: &str,
    value: impl std::fmt::Display,
) {
    if *has_param {
        out.push('&');
    }
    let _ = write!(out, "{key}={value}");
    *has_param = true;
}

fn cross_url(
    ctx: &FacetCtx<'_>,
    override_param: Option<(&str, Option<&str>)>,
    sort: &str,
    filter: &str,
) -> String {
    let mut out = String::with_capacity(ctx.base.len() + 64);
    out.push_str(ctx.base);
    out.push_str("/library/series?");
    let mut has_param = false;

    match override_param {
        Some(("source_id", Some(value))) => {
            if let Ok(parsed) = value.parse::<i64>() {
                push_query_display(&mut out, &mut has_param, "source_id", parsed);
            }
        }
        Some(("source_id", None)) => {}
        _ => {
            if let Some(value) = ctx.criteria.source_id {
                push_query_display(&mut out, &mut has_param, "source_id", value);
            }
        }
    }
    match override_param {
        Some(("category_id", Some(value))) => {
            if let Ok(parsed) = value.parse::<i32>() {
                push_query_display(&mut out, &mut has_param, "category_id", parsed);
            }
        }
        Some(("category_id", None)) => {}
        _ => {
            if let Some(value) = ctx.criteria.category_id {
                push_query_display(&mut out, &mut has_param, "category_id", value);
            }
        }
    }
    match override_param {
        Some(("status_id", Some(value))) => {
            if let Ok(parsed) = value.parse::<i32>() {
                push_query_display(&mut out, &mut has_param, "status_id", parsed);
            }
        }
        Some(("status_id", None)) => {}
        _ => {
            if let Some(value) = ctx.criteria.status_id {
                push_query_display(&mut out, &mut has_param, "status_id", value);
            }
        }
    }
    match override_param {
        Some(("lang_code", Some(value))) => {
            push_query_param(
                &mut out,
                &mut has_param,
                "lang_code",
                &encode_for_opds_url(value),
            );
        }
        Some(("lang_code", None)) => {}
        _ => {
            if let Some(value) = &ctx.criteria.lang_code {
                push_query_param(
                    &mut out,
                    &mut has_param,
                    "lang_code",
                    &encode_for_opds_url(value),
                );
            }
        }
    }
    match override_param {
        Some(("genre", Some(value))) => {
            push_query_param(
                &mut out,
                &mut has_param,
                "genre",
                &encode_for_opds_url(value),
            );
        }
        Some(("genre", None)) => {}
        _ => {
            if let Some(value) = &ctx.criteria.genre {
                push_query_param(
                    &mut out,
                    &mut has_param,
                    "genre",
                    &encode_for_opds_url(value),
                );
            }
        }
    }
    push_query_param(&mut out, &mut has_param, "sort", sort);
    push_query_param(&mut out, &mut has_param, "filter", filter);
    push_query_param(&mut out, &mut has_param, "lang", ctx.lang_tag);
    out
}

fn sort_facets(ctx: &FacetCtx<'_>) -> OpdsResult<Vec<OpdsFacet>> {
    let group = tr_bundle(ctx.bundle, "opds_facetgroup_sort_order")?;
    let mut facets = Vec::with_capacity(6);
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
            tr_bundle(ctx.bundle, key)?,
            cross_url(ctx, None, sort, ctx.filter),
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
    let group = tr_bundle(ctx.bundle, "opds_facetgroup_filter_content")?;
    let mut facets = Vec::with_capacity(5);
    for (filter, key) in [
        ("all", "opds_facet_filter_all"),
        ("unread", "opds_facet_filter_unread_only"),
        ("downloaded", "opds_facet_filter_downloaded"),
        ("ongoing", "opds_facet_filter_ongoing"),
        ("completed", "opds_facet_filter_completed"),
    ] {
        facets.push(facet(
            &group,
            tr_bundle(ctx.bundle, key)?,
            cross_url(ctx, None, ctx.sort, filter),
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
    let group = tr_bundle(ctx.bundle, cross.group_key)?;
    out.push(facet(
        &group,
        tr_bundle(ctx.bundle, cross.clear_key)?,
        cross_url(ctx, Some((cross.key, None)), ctx.sort, ctx.filter),
        cross.active.is_none(),
        None,
    ));
    for (value, title, count) in cross.values {
        let is_active = cross.active.as_deref() == Some(value.as_str());
        let href = cross_url(ctx, Some((cross.key, Some(&value))), ctx.sort, ctx.filter);
        out.push(facet(&group, title, href, is_active, count));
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
        let mut values = Vec::with_capacity(STATUS_TITLE_KEYS.len());
        for (id, key) in STATUS_TITLE_KEYS {
            values.push((
                id.to_string(),
                tr_bundle(ctx.bundle, key)?,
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
    lang_tag: &str,
    bundle: &Bundle,
    criteria: &OpdsMangaFilter,
) -> OpdsResult<Vec<OpdsFacet>> {
    let ctx = FacetCtx {
        base,
        lang_tag,
        bundle,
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
