use std::collections::HashMap;

use crate::db::Connection;
use turso::Value;

use crate::extension::{ContentWarning, proxy_icon_url};
use crate::manga::model::{SourceData, integer, optional_integer, text};
use crate::manga::{Error, Result, in_scope};
use crate::source::{PrefValue, Preference, SourceRegistry};

pub async fn get_source_list(
    conn: &Connection,
    registry: &SourceRegistry,
) -> Result<Vec<SourceData>> {
    let mut rows = conn
        .query(
            "SELECT s.id, s.name, s.lang, s.content_warning, e.pkg_name \
             FROM source s JOIN extension e ON e.id = s.extension",
            (),
        )
        .await?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await? {
        let source_id = integer(&row, 0)?;
        let Some(catalogue_source) = registry.or_null(source_id) else {
            continue;
        };
        let info = catalogue_source.info();
        let content_warning = optional_integer(&row, 3)?.unwrap_or(0);
        let is_nsfw = content_warning >= i64::from(ContentWarning::Mixed.ordinal());
        result.push(SourceData {
            id: source_id.to_string(),
            name: text(&row, 1)?,
            lang: text(&row, 2)?,
            icon_url: proxy_icon_url(&text(&row, 4)?),
            supports_latest: info.supports_latest,
            is_configurable: info.is_configurable,
            is_nsfw,
            display_name: info.display_name.clone(),
            base_url: info.base_url.clone(),
        });
    }
    Ok(result)
}

pub async fn get_source(
    conn: &Connection,
    registry: &SourceRegistry,
    source_id: i64,
) -> Result<Option<SourceData>> {
    let mut rows = conn
        .query(
            "SELECT s.name, s.lang, s.content_warning, e.pkg_name \
             FROM source s JOIN extension e ON e.id = s.extension \
             WHERE s.id = ?",
            (source_id,),
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let Some(catalogue_source) = registry.or_null(source_id) else {
        return Ok(None);
    };
    let info = catalogue_source.info();
    let content_warning = optional_integer(&row, 2)?.unwrap_or(0);
    let is_nsfw = content_warning >= i64::from(ContentWarning::Mixed.ordinal());
    Ok(Some(SourceData {
        id: source_id.to_string(),
        name: text(&row, 0)?,
        lang: text(&row, 1)?,
        icon_url: proxy_icon_url(&text(&row, 3)?),
        supports_latest: info.supports_latest,
        is_configurable: info.is_configurable,
        is_nsfw,
        display_name: info.display_name.clone(),
        base_url: info.base_url.clone(),
    }))
}

pub async fn get_source_preferences(
    registry: &SourceRegistry,
    source_id: i64,
) -> Result<Vec<Preference>> {
    let source = registry.or_stub(source_id);
    if !source.info().is_configurable {
        return Ok(Vec::new());
    }
    Ok(source.preferences().await?)
}

pub async fn set_source_preference(
    registry: &SourceRegistry,
    source_id: i64,
    position: usize,
    raw_value: &str,
) -> Result<Vec<Preference>> {
    let source = registry.or_stub(source_id);
    let prefs = source.preferences().await?;
    let pref = prefs
        .get(position)
        .ok_or_else(|| Error::Invalid(format!("preference position out of range: {position}")))?;
    if !preference_enabled(pref) {
        return Ok(prefs);
    }
    let value = parse_preference_value(pref, raw_value)?;
    let updated = source.set_preference(position, value).await?;
    registry.invalidate_filters(source_id);
    Ok(updated)
}

pub fn parse_preference_value(pref: &Preference, raw: &str) -> Result<PrefValue> {
    match pref {
        Preference::SwitchPreference { .. } | Preference::CheckBoxPreference { .. } => {
            Ok(PrefValue::Bool(raw.eq_ignore_ascii_case("true")))
        }
        Preference::EditTextPreference { .. } | Preference::ListPreference { .. } => {
            Ok(PrefValue::Text(raw.to_owned()))
        }
        Preference::MultiSelectListPreference { .. } => {
            let values: Vec<String> =
                serde_json::from_str(raw).map_err(|error| Error::Invalid(error.to_string()))?;
            Ok(PrefValue::Multi(values))
        }
    }
}

fn preference_enabled(pref: &Preference) -> bool {
    match pref {
        Preference::SwitchPreference { enabled, .. }
        | Preference::CheckBoxPreference { enabled, .. }
        | Preference::EditTextPreference { enabled, .. }
        | Preference::ListPreference { enabled, .. }
        | Preference::MultiSelectListPreference { enabled, .. } => *enabled,
    }
}

pub async fn get_sources_meta_maps(
    conn: &Connection,
    user_id: i32,
    ids: &[i64],
) -> Result<HashMap<i64, HashMap<String, String>>> {
    let mut result: HashMap<i64, HashMap<String, String>> = HashMap::new();
    if ids.is_empty() {
        return Ok(result);
    }
    let placeholders = vec!["?"; ids.len()].join(", ");
    let sql = format!(
        "SELECT source_ref, meta_key, value FROM sourcemeta \
         WHERE user_id = ? AND source_ref IN ({placeholders})"
    );
    let mut params = Vec::with_capacity(ids.len() + 1);
    params.push(Value::Integer(i64::from(user_id)));
    for id in ids {
        params.push(Value::Integer(*id));
    }
    let mut rows = conn.query(&sql, params).await?;
    while let Some(row) = rows.next().await? {
        let source_ref = integer(&row, 0)?;
        let key = text(&row, 1)?;
        let value = text(&row, 2)?;
        result.entry(source_ref).or_default().insert(key, value);
    }
    Ok(result)
}

pub async fn modify_source_meta(
    conn: &Connection,
    user_id: i32,
    source_id: i64,
    key: &str,
    value: &str,
) -> Result<()> {
    let mut outer = HashMap::new();
    let mut inner = HashMap::new();
    inner.insert(key.to_owned(), value.to_owned());
    outer.insert(source_id, inner);
    modify_source_metas(conn, user_id, &outer).await
}

pub async fn modify_source_metas<S1: std::hash::BuildHasher, S2: std::hash::BuildHasher>(
    conn: &Connection,
    user_id: i32,
    meta_by_source_ids: &HashMap<i64, HashMap<String, String, S2>, S1>,
) -> Result<()> {
    in_scope(conn, async |conn| {
        for (source_id, entries) in meta_by_source_ids {
            for (key, value) in entries {
                conn.execute(
                    "INSERT INTO sourcemeta (meta_key, value, source_ref, user_id) \
                     VALUES (?1, ?2, ?3, ?4) \
                     ON CONFLICT (user_id, source_ref, meta_key) DO UPDATE SET value = excluded.value",
                    (key.as_str(), value.as_str(), *source_id, user_id),
                )
                .await?;
            }
        }
        Ok(())
    })
    .await
}
