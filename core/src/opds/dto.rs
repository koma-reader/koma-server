use crate::opds::strings::encode_for_opds_url;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrimaryFilterType {
    #[default]
    None,
    Source,
    Category,
    Genre,
    Status,
    Language,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsMangaFilter {
    pub source_id: Option<i64>,
    pub category_id: Option<i32>,
    pub status_id: Option<i32>,
    pub lang_code: Option<String>,
    pub genre: Option<String>,
    pub sort: Option<String>,
    pub filter: Option<String>,
    pub page_number: Option<i32>,
    pub primary_filter: PrimaryFilterType,
}

impl OpdsMangaFilter {
    #[must_use]
    pub fn from_query<F>(query: F, primary_filter: PrimaryFilterType) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        Self {
            source_id: query("source_id").and_then(|value| value.parse().ok()),
            category_id: query("category_id").and_then(|value| value.parse().ok()),
            status_id: query("status_id").and_then(|value| value.parse().ok()),
            lang_code: query("lang_code"),
            genre: query("genre"),
            sort: query("sort"),
            filter: query("filter"),
            page_number: None,
            primary_filter,
        }
    }

    #[must_use]
    pub fn to_cross_filter_query_parameters(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(value) = self.source_id {
            parts.push(format!("source_id={value}"));
        }
        if let Some(value) = self.category_id {
            parts.push(format!("category_id={value}"));
        }
        if let Some(value) = self.status_id {
            parts.push(format!("status_id={value}"));
        }
        if let Some(value) = &self.lang_code {
            parts.push(format!("lang_code={}", encode_for_opds_url(value)));
        }
        if let Some(value) = &self.genre {
            parts.push(format!("genre={}", encode_for_opds_url(value)));
        }
        parts.join("&")
    }

    #[must_use]
    pub fn without(&self, key: &str) -> Self {
        let mut result = self.clone();
        match key {
            "source_id" => result.source_id = None,
            "category_id" => result.category_id = None,
            "status_id" => result.status_id = None,
            "lang_code" => result.lang_code = None,
            "genre" => result.genre = None,
            _ => {}
        }
        result
    }

    #[must_use]
    pub fn with(&self, key: &str, value: &str) -> Self {
        let mut result = self.clone();
        match key {
            "source_id" => result.source_id = value.parse().ok(),
            "category_id" => result.category_id = value.parse().ok(),
            "status_id" => result.status_id = value.parse().ok(),
            "lang_code" => result.lang_code = Some(value.to_owned()),
            "genre" => result.genre = Some(value.to_owned()),
            _ => {}
        }
        result
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsCategoryNavEntry {
    pub id: i32,
    pub name: String,
    pub manga_count: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpdsChapterListAcqEntry {
    pub id: i32,
    pub manga_id: i32,
    pub name: String,
    pub upload_date: i64,
    pub chapter_number: f32,
    pub scanlator: Option<String>,
    pub read: bool,
    pub last_page_read: i32,
    pub last_read_at: i64,
    pub source_order: i32,
    pub page_count: i32,
    pub downloaded: bool,
    pub url: Option<String>,
    pub cbz_file_size: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsFacet {
    pub group: String,
    pub title: String,
    pub href: String,
    pub is_active: bool,
    pub count: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsGenreNavEntry {
    pub id: String,
    pub title: String,
    pub manga_count: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsLanguageNavEntry {
    pub id: String,
    pub title: String,
    pub manga_count: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsLibraryFeedResult {
    pub manga_entries: Vec<OpdsMangaAcqEntry>,
    pub total_count: i64,
    pub feed_title_component: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsMangaAcqEntry {
    pub id: i32,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub last_fetched_at: i64,
    pub author: Option<String>,
    pub genres: Vec<String>,
    pub description: Option<String>,
    pub status: i32,
    pub source_name: String,
    pub source_lang: String,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpdsMangaChapterAcqEntry {
    pub chapter: OpdsChapterListAcqEntry,
    pub manga: OpdsMangaDetails,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsMangaDetails {
    pub id: i32,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub author: Option<String>,
    pub total_chapters: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsRootNavEntry {
    pub id: String,
    pub title: String,
    pub description: String,
    pub link_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsSearchCriteria {
    pub query: Option<String>,
    pub author: Option<String>,
    pub title: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsSourceNavEntry {
    pub id: i64,
    pub name: String,
    pub icon_url: Option<String>,
    pub manga_count: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsStatusNavEntry {
    pub id: i32,
    pub title: String,
    pub manga_count: i64,
}

#[cfg(test)]
mod tests {
    use super::{OpdsMangaFilter, PrimaryFilterType};
    use crate::opds::fixtures::{rows, to_hex, unhex};

    fn optional_number<T: std::str::FromStr>(value: &str) -> Option<T> {
        if value == "-" {
            None
        } else {
            value.parse().ok()
        }
    }

    fn optional_string(value: &str) -> Option<String> {
        if value == "-" {
            None
        } else {
            Some(unhex(value))
        }
    }

    fn parse_fields(fields: &[String]) -> OpdsMangaFilter {
        OpdsMangaFilter {
            source_id: optional_number(&fields[0]),
            category_id: optional_number(&fields[1]),
            status_id: optional_number(&fields[2]),
            lang_code: optional_string(&fields[3]),
            genre: optional_string(&fields[4]),
            sort: optional_string(&fields[5]),
            filter: optional_string(&fields[6]),
            primary_filter: match fields[7].as_str() {
                "SOURCE" => PrimaryFilterType::Source,
                "CATEGORY" => PrimaryFilterType::Category,
                "GENRE" => PrimaryFilterType::Genre,
                "STATUS" => PrimaryFilterType::Status,
                "LANGUAGE" => PrimaryFilterType::Language,
                _ => PrimaryFilterType::None,
            },
            page_number: None,
        }
    }

    fn format_fields(filter: &OpdsMangaFilter) -> Vec<String> {
        vec![
            filter
                .source_id
                .map_or_else(|| String::from("-"), |v| v.to_string()),
            filter
                .category_id
                .map_or_else(|| String::from("-"), |v| v.to_string()),
            filter
                .status_id
                .map_or_else(|| String::from("-"), |v| v.to_string()),
            filter
                .lang_code
                .as_ref()
                .map_or_else(|| String::from("-"), |v| hex(v)),
            filter
                .genre
                .as_ref()
                .map_or_else(|| String::from("-"), |v| hex(v)),
            filter
                .sort
                .as_ref()
                .map_or_else(|| String::from("-"), |v| hex(v)),
            filter
                .filter
                .as_ref()
                .map_or_else(|| String::from("-"), |v| hex(v)),
            format!("{:?}", filter.primary_filter).to_uppercase(),
            hex(&filter.to_cross_filter_query_parameters()),
        ]
    }

    fn hex(value: &str) -> String {
        to_hex(value)
    }

    #[test]
    fn filters_match_the_original() {
        let data = include_str!("../../tests/fixtures/opds/filter.tsv");
        for row in rows(data) {
            let input = parse_fields(&row[2..11]);
            let expected: Vec<String> = row[11..20].to_vec();
            let result = if row[1] == "identity" {
                input.clone()
            } else if let Some(key) = row[1].strip_prefix("without:") {
                input.without(&unhex(key))
            } else {
                let rest = row[1].strip_prefix("with:").unwrap();
                let (key, value) = rest.split_once(':').unwrap();
                input.with(&unhex(key), &unhex(value))
            };
            assert_eq!(
                format_fields(&result),
                expected,
                "case {} op {}",
                row[0],
                row[1]
            );
        }
    }
}
