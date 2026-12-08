use std::collections::BTreeMap;

use crate::db::Connection;

use crate::extension::model::ContentWarning;
use crate::extension::parse::proxy_icon_url;
use crate::opds::dto::{
    OpdsCategoryNavEntry, OpdsGenreNavEntry, OpdsLanguageNavEntry, OpdsMangaFilter,
    OpdsSourceNavEntry,
};
use crate::opds::error::OpdsResult;
use crate::opds::repository::{
    Sql, count, fetch_all, fetch_first, int_at, opt_text_at, push_filters, push_manga_base,
    setting_i64, text_at, to_i32,
};
use crate::opds::strings::{encode_for_opds_url, format_source_name};

pub const STATUS_TITLE_KEYS: [(i32, &str); 7] = [
    (0, "manga_status_unknown"),
    (1, "manga_status_ongoing"),
    (2, "manga_status_completed"),
    (3, "manga_status_licensed"),
    (4, "manga_status_publishing_finished"),
    (5, "manga_status_cancelled"),
    (6, "manga_status_on_hiatus"),
];

fn titlecase_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[must_use]
pub fn language_display_name(code: &str) -> String {
    let name = match code {
        "en" => "English",
        "ja" => "Japanese",
        "ko" => "Korean",
        "zh" => "Chinese",
        "fr" => "French",
        "de" => "German",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        "ru" => "Russian",
        "ar" => "Arabic",
        "pl" => "Polish",
        "id" => "Indonesian",
        "th" => "Thai",
        "vi" => "Vietnamese",
        "tr" => "Turkish",
        "uk" => "Ukrainian",
        "nl" => "Dutch",
        "hi" => "Hindi",
        "ms" => "Malay",
        "cs" => "Czech",
        "hu" => "Hungarian",
        "ro" => "Romanian",
        "sv" => "Swedish",
        "fi" => "Finnish",
        "el" => "Greek",
        "he" => "Hebrew",
        "da" => "Danish",
        "no" => "Norwegian",
        "tl" => "Tagalog",
        "bg" => "Bulgarian",
        "ca" => "Catalan",
        "fa" => "Persian",
        "sr" => "Serbian",
        "hr" => "Croatian",
        "sk" => "Slovak",
        "lt" => "Lithuanian",
        _ if code.len() > 8 => return code.to_owned(),
        _ => return titlecase_first(code),
    };
    name.to_owned()
}

async fn page_slice<T>(
    conn: &Connection,
    user_id: i64,
    page_num: Option<i64>,
    items: Vec<T>,
) -> OpdsResult<Vec<T>> {
    let Some(page) = page_num else {
        return Ok(items);
    };
    let per_page = setting_i64(conn, user_id, "opdsItemsPerPage").await?;
    let skip = usize::try_from((page - 1) * per_page).unwrap_or(usize::MAX);
    let take = usize::try_from(per_page).unwrap_or(0);
    Ok(items.into_iter().skip(skip).take(take).collect())
}

fn total_of<T>(items: &[T]) -> i64 {
    i64::try_from(items.len()).unwrap_or(i64::MAX)
}

pub async fn get_explore_sources(
    conn: &Connection,
    user_id: i64,
    page_num: i64,
    include_nsfw: bool,
) -> OpdsResult<(Vec<OpdsSourceNavEntry>, i64)> {
    let mut base = Sql::new(
        " FROM source s LEFT JOIN extension e ON e.id = s.extension WHERE e.is_installed = 1",
    );
    if !include_nsfw {
        base.push(" AND s.content_warning < ")
            .int(i64::from(ContentWarning::Mixed.ordinal()));
    }

    let mut count_sql = Sql::new("SELECT COUNT(s.id)");
    count_sql.append(base.clone());
    let total = count(conn, &count_sql).await?;

    let per_page = setting_i64(conn, user_id, "opdsItemsPerPage").await?;
    let mut sql = Sql::new("SELECT s.id, s.name, s.lang, e.pkg_name");
    sql.append(base);
    sql.push(" ORDER BY s.name ASC LIMIT ")
        .int(per_page)
        .push(" OFFSET ")
        .int((page_num - 1) * per_page);
    let sources = fetch_all(conn, &sql, |row| {
        let name = text_at(row, 1)?;
        let lang = text_at(row, 2)?;
        Ok(OpdsSourceNavEntry {
            id: int_at(row, 0)?,
            name: format_source_name(&name, Some(&lang)),
            icon_url: Some(proxy_icon_url(&text_at(row, 3)?)),
            manga_count: None,
        })
    })
    .await?;
    Ok((sources, total))
}

pub async fn get_library_sources(
    conn: &Connection,
    user_id: i64,
    page_num: Option<i64>,
    active: &OpdsMangaFilter,
) -> OpdsResult<(Vec<OpdsSourceNavEntry>, i64)> {
    let mut sql = Sql::new("SELECT s.id, s.name, s.lang, e.pkg_name, COUNT(DISTINCT m.id)");
    push_manga_base(&mut sql, user_id, active);
    sql.push(" LEFT JOIN extension e ON e.id = s.extension WHERE mu.in_library = 1");
    push_filters(&mut sql, user_id, active, "source_id");
    sql.push(" GROUP BY s.id, s.name, s.lang, e.pkg_name ORDER BY s.name ASC");
    let sources = fetch_all(conn, &sql, |row| {
        let name = text_at(row, 1)?;
        let lang = text_at(row, 2)?;
        Ok(OpdsSourceNavEntry {
            id: int_at(row, 0)?,
            name: format_source_name(&name, Some(&lang)),
            icon_url: Some(proxy_icon_url(&text_at(row, 3)?)),
            manga_count: Some(int_at(row, 4)?),
        })
    })
    .await?;
    let total = total_of(&sources);
    Ok((page_slice(conn, user_id, page_num, sources).await?, total))
}

pub async fn get_source_details(
    conn: &Connection,
    source_id: i64,
) -> OpdsResult<Option<(String, String)>> {
    let mut sql = Sql::new(
        "SELECT s.name, s.lang, e.pkg_name FROM source s LEFT JOIN extension e ON e.id = s.extension WHERE s.id = ",
    );
    sql.int(source_id);
    fetch_first(conn, &sql, |row| {
        let name = text_at(row, 0)?;
        let lang = text_at(row, 1)?;
        Ok((
            format_source_name(&name, Some(&lang)),
            proxy_icon_url(&text_at(row, 2)?),
        ))
    })
    .await
}

pub async fn get_categories(
    conn: &Connection,
    user_id: i64,
    page_num: Option<i64>,
    active: &OpdsMangaFilter,
) -> OpdsResult<(Vec<OpdsCategoryNavEntry>, i64)> {
    let mut sql = Sql::new(
        "SELECT ca.id, ca.name, COUNT(DISTINCT m.id) FROM category ca INNER JOIN categorymanga cm ON cm.category = ca.id AND cm.user_id = ",
    );
    sql.int(user_id)
        .push(" INNER JOIN manga m ON m.id = cm.manga LEFT JOIN mangauser mu ON mu.manga = m.id AND mu.user_id = ")
        .int(user_id)
        .push(" INNER JOIN source s ON s.id = m.source WHERE mu.in_library = 1");
    push_filters(&mut sql, user_id, active, "category_id");
    sql.push(" GROUP BY ca.id, ca.name ORDER BY ca.sort_order ASC");
    let categories = fetch_all(conn, &sql, |row| {
        Ok(OpdsCategoryNavEntry {
            id: to_i32(int_at(row, 0)?)?,
            name: text_at(row, 1)?,
            manga_count: int_at(row, 2)?,
        })
    })
    .await?;
    let total = total_of(&categories);
    Ok((
        page_slice(conn, user_id, page_num, categories).await?,
        total,
    ))
}

pub async fn get_genres(
    conn: &Connection,
    user_id: i64,
    page_num: Option<i64>,
    active: &OpdsMangaFilter,
) -> OpdsResult<(Vec<OpdsGenreNavEntry>, i64)> {
    let mut sql = Sql::new("SELECT m.genre");
    push_manga_base(&mut sql, user_id, active);
    sql.push(" WHERE mu.in_library = 1");
    push_filters(&mut sql, user_id, active, "genre");
    let genre_values = fetch_all(conn, &sql, |row| opt_text_at(row, 0)).await?;

    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    for value in genre_values.into_iter().flatten() {
        for name in value
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            if let Some(count) = counts.get_mut(name) {
                *count += 1;
            } else {
                counts.insert(name.to_owned(), 1);
            }
        }
    }
    let genres: Vec<OpdsGenreNavEntry> = counts
        .into_iter()
        .map(|(name, manga_count)| OpdsGenreNavEntry {
            id: encode_for_opds_url(&name),
            title: name,
            manga_count,
        })
        .collect();
    let total = total_of(&genres);
    Ok((page_slice(conn, user_id, page_num, genres).await?, total))
}

pub async fn get_status_counts(
    conn: &Connection,
    user_id: i64,
    active: &OpdsMangaFilter,
) -> OpdsResult<BTreeMap<i32, i64>> {
    let mut sql = Sql::new("SELECT m.status, COUNT(DISTINCT m.id)");
    push_manga_base(&mut sql, user_id, active);
    sql.push(" WHERE mu.in_library = 1");
    push_filters(&mut sql, user_id, active, "status_id");
    sql.push(" GROUP BY m.status");
    let pairs = fetch_all(conn, &sql, |row| {
        Ok((to_i32(int_at(row, 0)?)?, int_at(row, 1)?))
    })
    .await?;
    Ok(pairs.into_iter().collect())
}

pub async fn get_content_languages(
    conn: &Connection,
    user_id: i64,
    page_num: Option<i64>,
    active: &OpdsMangaFilter,
) -> OpdsResult<(Vec<OpdsLanguageNavEntry>, i64)> {
    let mut sql = Sql::new("SELECT s.lang, COUNT(DISTINCT m.id)");
    push_manga_base(&mut sql, user_id, active);
    sql.push(" WHERE mu.in_library = 1");
    push_filters(&mut sql, user_id, active, "lang_code");
    sql.push(" GROUP BY s.lang ORDER BY s.lang ASC");
    let pairs = fetch_all(conn, &sql, |row| Ok((text_at(row, 0)?, int_at(row, 1)?))).await?;
    let languages: Vec<OpdsLanguageNavEntry> = pairs
        .into_iter()
        .map(|(id, manga_count)| OpdsLanguageNavEntry {
            title: language_display_name(&id),
            id,
            manga_count,
        })
        .collect();
    let total = total_of(&languages);
    Ok((page_slice(conn, user_id, page_num, languages).await?, total))
}
