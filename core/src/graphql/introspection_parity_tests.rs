use std::collections::BTreeSet;

use serde_json::Value;

const RECORDED: &str = include_str!("../../tests/fixtures/graphql/c008-introspection.body");

const TACHIYOMIX_17_ALLOWLIST: &[&str] = &[
    "ChapterPageMusicType kind OBJECT",
    "ChapterPageMusicType.musicKey: String! deprecated=false",
    "ChapterPageMusicType.pageIndex: Int! deprecated=false",
    "ChapterPageMusicType.url: String! deprecated=false",
    "ChapterStatsType kind OBJECT",
    "ChapterStatsType.likes: LongString deprecated=false",
    "ChapterStatsType.views: LongString deprecated=false",
    "ChapterThumbnailType kind OBJECT",
    "ChapterThumbnailType.aspectRatio: Float! deprecated=false",
    "ChapterThumbnailType.rawUrl: String! deprecated=false",
    "ChapterThumbnailType.url: String! deprecated=false",
    "ChapterType.chapterLanguage: String deprecated=false",
    "ChapterType.chapterStats: ChapterStatsType deprecated=false",
    "ChapterType.contentAccess: ContentAccessType deprecated=false",
    "ChapterType.hasMusic: Boolean deprecated=false",
    "ChapterType.note: String deprecated=false",
    "ChapterType.number: String deprecated=false",
    "ChapterType.pageMusic: [ChapterPageMusicType!] deprecated=false",
    "ChapterType.scanlators: [String!] deprecated=false",
    "ChapterType.thumbnail: ChapterThumbnailType deprecated=false",
    "ChapterType.volume: String deprecated=false",
    "ContentAccessKind enum LOCKED deprecated=false",
    "ContentAccessKind enum OPEN deprecated=false",
    "ContentAccessKind enum SCHEDULED deprecated=false",
    "ContentAccessKind enum UNLOCKED deprecated=false",
    "ContentAccessKind kind ENUM",
    "ContentAccessType kind OBJECT",
    "ContentAccessType.kind: ContentAccessKind! deprecated=false",
    "ContentAccessType.unlockAtMs: LongString deprecated=false",
    "ContentRating enum ADULTS deprecated=false",
    "ContentRating enum EVERYONE deprecated=false",
    "ContentRating enum MATURE deprecated=false",
    "ContentRating enum TEEN deprecated=false",
    "ContentRating kind ENUM",
    "ExternalLinkType kind OBJECT",
    "ExternalLinkType.label: String! deprecated=false",
    "ExternalLinkType.language: String deprecated=false",
    "ExternalLinkType.url: String! deprecated=false",
    "ExtraInfoType kind OBJECT",
    "ExtraInfoType.label: String! deprecated=false",
    "ExtraInfoType.value: String! deprecated=false",
    "MangaRatingType kind OBJECT",
    "MangaRatingType.score: Int! deprecated=false",
    "MangaRatingType.votes: Int deprecated=false",
    "MangaStatsType kind OBJECT",
    "MangaStatsType.followers: LongString deprecated=false",
    "MangaStatsType.likes: LongString deprecated=false",
    "MangaStatsType.views: LongString deprecated=false",
    "MangaStatus enum DROPPED deprecated=false",
    "MangaStatus enum UPCOMING deprecated=false",
    "MangaTrackerIdType kind OBJECT",
    "MangaTrackerIdType.id: String! deprecated=false",
    "MangaTrackerIdType.tracker: String! deprecated=false",
    "MangaType.altTitles: [String!] deprecated=false",
    "MangaType.bannerUrl: String deprecated=false",
    "MangaType.contentRating: ContentRating deprecated=false",
    "MangaType.externalLinks: [ExternalLinkType!] deprecated=false",
    "MangaType.extraInfo: [ExtraInfoType!] deprecated=false",
    "MangaType.mangaLanguage: String deprecated=false",
    "MangaType.originalLanguage: String deprecated=false",
    "MangaType.rating: MangaRatingType deprecated=false",
    "MangaType.rawBannerUrl: String deprecated=false",
    "MangaType.readingMode: ReadingMode deprecated=false",
    "MangaType.relatedMangas: [MangaType!] deprecated=false",
    "MangaType.stats: MangaStatsType deprecated=false",
    "MangaType.trackerIds: [MangaTrackerIdType!] deprecated=false",
    "Query.resolveSourceUrl(sourceId): LongString! = null",
    "Query.resolveSourceUrl(url): String! = null",
    "Query.resolveSourceUrl: ResolvedSourceResourceType deprecated=false",
    "ReadingMode enum LEFT_TO_RIGHT deprecated=false",
    "ReadingMode enum LONG_STRIP deprecated=false",
    "ReadingMode enum RIGHT_TO_LEFT deprecated=false",
    "ReadingMode kind ENUM",
    "ResolvedSourceResourceType kind OBJECT",
    "ResolvedSourceResourceType.chapter: ChapterType deprecated=false",
    "ResolvedSourceResourceType.manga: MangaType! deprecated=false",
    "SourceType.isResolvable(url): String! = null",
    "SourceType.isResolvable: Boolean deprecated=false",
    "SourceType.language: String deprecated=false",
];

fn type_ref(value: &Value) -> String {
    match value["kind"].as_str() {
        Some("NON_NULL") => format!("{}!", type_ref(&value["ofType"])),
        Some("LIST") => format!("[{}]", type_ref(&value["ofType"])),
        _ => value["name"].as_str().unwrap_or("?").to_owned(),
    }
}

fn input_value(owner: &str, value: &Value) -> String {
    format!(
        "{owner}({}): {} = {}",
        value["name"].as_str().unwrap_or("?"),
        type_ref(&value["type"]),
        value["defaultValue"]
    )
}

pub fn signature(schema: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for root in ["queryType", "mutationType", "subscriptionType"] {
        out.insert(format!("root {root} = {}", schema[root]["name"]));
    }
    for ty in schema["types"].as_array().into_iter().flatten() {
        let name = ty["name"].as_str().unwrap_or("?");
        if name.starts_with("__") {
            continue;
        }
        out.insert(format!(
            "{name} kind {}",
            ty["kind"].as_str().unwrap_or("?")
        ));
        for field in ty["fields"].as_array().into_iter().flatten() {
            let field_name = format!("{name}.{}", field["name"].as_str().unwrap_or("?"));
            out.insert(format!(
                "{field_name}: {} deprecated={}",
                type_ref(&field["type"]),
                field["isDeprecated"]
            ));
            for arg in field["args"].as_array().into_iter().flatten() {
                out.insert(input_value(&field_name, arg));
            }
        }
        for field in ty["inputFields"].as_array().into_iter().flatten() {
            out.insert(input_value(name, field));
        }
        for value in ty["enumValues"].as_array().into_iter().flatten() {
            out.insert(format!(
                "{name} enum {} deprecated={}",
                value["name"].as_str().unwrap_or("?"),
                value["isDeprecated"]
            ));
        }
        for interface in ty["interfaces"].as_array().into_iter().flatten() {
            out.insert(format!("{name} implements {}", type_ref(interface)));
        }
        for possible in ty["possibleTypes"].as_array().into_iter().flatten() {
            out.insert(format!("{name} possible {}", type_ref(possible)));
        }
    }
    for directive in schema["directives"].as_array().into_iter().flatten() {
        let name = format!("@{}", directive["name"].as_str().unwrap_or("?"));
        out.insert(format!("{name} on {}", directive["locations"]));
        for arg in directive["args"].as_array().into_iter().flatten() {
            out.insert(input_value(&name, arg));
        }
    }
    out
}

fn recorded_query() -> String {
    let case = include_str!("../../../app-cases/http/c008-graphql-introspection.toml");
    let body = case
        .lines()
        .find_map(|line| line.strip_prefix("body = '"))
        .and_then(|rest| rest.strip_suffix('\''))
        .unwrap();
    let request: Value = serde_json::from_str(body).unwrap();
    request["query"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn schema_matches_recorded_kotlin_introspection() {
    let recorded: Value = serde_json::from_str(RECORDED).unwrap();
    let response = super::schema::build_schema()
        .execute(recorded_query())
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let ours = response.data.into_json().unwrap();
    let want = signature(&recorded["data"]["__schema"]);
    let got = signature(&ours["__schema"]);
    let missing: Vec<_> = want.difference(&got).collect();
    let extra: Vec<_> = got.difference(&want).collect();
    if let Ok(path) = std::env::var("INTROSPECTION_DIFF_OUT") {
        let text = format!(
            "MISSING {}\n{}\nEXTRA {}\n{}\n",
            missing.len(),
            missing
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            extra.len(),
            extra
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        );
        std::fs::write(path, text).unwrap();
    }
    let allowlist: BTreeSet<&str> = TACHIYOMIX_17_ALLOWLIST.iter().copied().collect();
    let unexpected_extra: Vec<_> = extra
        .iter()
        .copied()
        .filter(|item| !allowlist.contains(item.as_str()))
        .collect();
    let stale_allowlist: Vec<_> = allowlist
        .iter()
        .copied()
        .filter(|item| !extra.iter().any(|got_item| got_item.as_str() == *item))
        .collect();
    assert!(
        missing.is_empty() && unexpected_extra.is_empty() && stale_allowlist.is_empty(),
        "introspection differs from Kotlin + Tachiyomix 1.7 allowlist: missing={missing:?} unexpected_extra={unexpected_extra:?} stale_allowlist={stale_allowlist:?}"
    );
}
