use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use crate::library::{Category, IncludeOrExclude, Manga, MangaStatus, UpdateStrategy};

use super::model::{CategoryUpdateStatus, SkipRules};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduleTiming {
    pub interval_ms: i64,
    pub time_to_next_execution_ms: i64,
    pub trigger_immediately: bool,
    pub save_initial_timestamp: bool,
}

#[must_use]
pub fn partition_categories(
    categories: &[Category],
    force_all: bool,
) -> (Vec<Category>, Vec<Category>, Vec<Category>) {
    let mut excluded = Vec::new();
    let mut included = Vec::new();
    let mut unset = Vec::new();

    for category in categories {
        match category.include_in_update {
            IncludeOrExclude::Exclude => excluded.push(category.clone()),
            IncludeOrExclude::Include => included.push(category.clone()),
            IncludeOrExclude::Unset => unset.push(category.clone()),
        }
    }

    let to_update = if force_all {
        categories.to_vec()
    } else if included.is_empty() {
        unset
    } else {
        included
    };

    let to_update_ids: HashSet<i32> = to_update.iter().map(|cat| cat.id).collect();
    let skipped = categories
        .iter()
        .filter(|cat| !to_update_ids.contains(&cat.id))
        .cloned()
        .collect();

    (to_update, skipped, excluded)
}

#[must_use]
pub fn filter_mangas(
    mangas: &[Manga],
    mangas_to_categories: &IndexMap<i32, Vec<Category>>,
    excluded_categories: &[Category],
    rules: SkipRules,
    force_all: bool,
) -> (Vec<Manga>, Vec<Manga>) {
    let excluded_ids: HashSet<i32> = excluded_categories.iter().map(|cat| cat.id).collect();

    let mut to_update = Vec::new();
    let mut skipped = Vec::new();

    for manga in mangas {
        let passes = manga.update_strategy == UpdateStrategy::AlwaysUpdate
            && (!rules.exclude_unread_chapters || manga.unread_count == 0)
            && (!(manga.initialized && rules.exclude_not_started)
                || manga.last_read_at.unwrap_or(0) > 0
                || manga.chapter_count > manga.unread_count)
            && (!rules.exclude_completed || manga.status != MangaStatus::Completed)
            && (force_all
                || !mangas_to_categories
                    .get(&manga.id)
                    .is_some_and(|cats| cats.iter().any(|cat| excluded_ids.contains(&cat.id))));

        if passes {
            to_update.push(manga.clone());
        } else {
            skipped.push(manga.clone());
        }
    }

    to_update.sort_by(|left, right| compare_ignore_case(&left.title, &right.title));
    (to_update, skipped)
}

#[must_use]
pub fn merge_category_status_maps<S: std::hash::BuildHasher>(
    existing: &HashMap<CategoryUpdateStatus, Vec<Category>, S>,
    new: &HashMap<CategoryUpdateStatus, Vec<Category>, S>,
) -> HashMap<CategoryUpdateStatus, Vec<Category>> {
    let mut merged: HashMap<CategoryUpdateStatus, Vec<Category>> = existing
        .iter()
        .map(|(status, categories)| (*status, categories.clone()))
        .collect();
    for (status, categories) in new {
        let entry = merged.entry(*status).or_default();
        let mut seen: HashSet<i32> = entry.iter().map(|cat| cat.id).collect();
        for category in categories {
            if seen.insert(category.id) {
                entry.push(category.clone());
            }
        }
    }
    merged
}

#[must_use]
pub fn compute_schedule_timing(
    interval_hours: f64,
    last_automated_update_ms: i64,
    now_ms: i64,
) -> Option<ScheduleTiming> {
    if !interval_hours.is_finite() || interval_hours <= 0.0 {
        return None;
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "interval_hours is validated finite and positive; matches Kotlin Duration.inWholeMilliseconds"
    )]
    let interval_ms = (interval_hours * 3_600_000.0) as i64;
    if interval_ms <= 0 {
        return None;
    }

    let is_initial = last_automated_update_ms == 0;
    let time_to_next_execution_ms = if is_initial {
        interval_ms
    } else {
        (interval_ms - (now_ms - last_automated_update_ms)).rem_euclid(interval_ms)
    };

    let trigger_immediately = !is_initial && (now_ms - last_automated_update_ms) >= interval_ms;

    Some(ScheduleTiming {
        interval_ms,
        time_to_next_execution_ms,
        trigger_immediately,
        save_initial_timestamp: is_initial,
    })
}

fn compare_ignore_case(left: &str, right: &str) -> std::cmp::Ordering {
    if left.is_ascii() && right.is_ascii() {
        for (&a, &b) in left.as_bytes().iter().zip(right.as_bytes()) {
            if a != b {
                let cmp = a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase());
                if cmp != std::cmp::Ordering::Equal {
                    return cmp;
                }
            }
        }
        return left.len().cmp(&right.len());
    }
    let mut left_chars = left.chars();
    let mut right_chars = right.chars();
    loop {
        match (left_chars.next(), right_chars.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(a), Some(b)) => {
                if a == b {
                    continue;
                }
                if a.is_ascii() && b.is_ascii() {
                    let cmp = a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase());
                    if cmp != std::cmp::Ordering::Equal {
                        return cmp;
                    }
                    continue;
                }
                let a_upper = a.to_uppercase().next().unwrap_or(a);
                let b_upper = b.to_uppercase().next().unwrap_or(b);
                if a_upper != b_upper {
                    let a_lower = a_upper.to_lowercase().next().unwrap_or(a_upper);
                    let b_lower = b_upper.to_lowercase().next().unwrap_or(b_upper);
                    if a_lower != b_lower {
                        return a_lower.cmp(&b_lower);
                    }
                }
            }
        }
    }
}
