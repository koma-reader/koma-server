use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::db::Connection;
use async_trait::async_trait;
use serde_json::{Map, Value as JsonValue};

use super::*;
use crate::db;
use crate::library::{
    IncludeOrExclude, MangaStatus, UpdateStrategy, add_manga_to_category, add_manga_to_library,
    create_category, update_category,
};
use crate::source::{
    Fetched, Filter, FilterChange, HostSource, MangaUpdate, MangasPage, Page, PrefValue,
    Preference, ProgressTx, SChapter, SManga, SortSelection, Source, SourceError, SourceInfo,
    SourceRegistry, TriState, UpdateStrategy as ApiUpdateStrategy,
};

struct FakeSource {
    info: SourceInfo,
    popular_page: MangasPage,
    latest_page: MangasPage,
    search_page: MangasPage,
    filters_list: Vec<Filter>,
    manga_detail: SManga,
    real_url: Option<String>,
    prefs: Mutex<Vec<Preference>>,
    last_search: Mutex<Option<(i32, String, Vec<FilterChange>)>>,
}

impl FakeSource {
    fn new(id: i64, supports_latest: bool, is_configurable: bool) -> Self {
        Self {
            info: SourceInfo {
                id,
                name: format!("Source {id}"),
                lang: "en".to_owned(),
                supports_latest,
                is_configurable,
                display_name: format!("Source {id} (EN)"),
                base_url: Some("https://example.test".to_owned()),
                home_url: None,
            },
            popular_page: MangasPage {
                mangas: vec![
                    SManga {
                        url: "/manga/one".to_owned(),
                        title: Some("Manga One".to_owned()),
                        thumbnail_url: Some("https://img.test/1.jpg".to_owned()),
                        artist: Some("Artist A".to_owned()),
                        author: Some("Author A".to_owned()),
                        description: Some("Desc 1".to_owned()),
                        genre: Some("Action, Comedy".to_owned()),
                        status: 1,
                        update_strategy: ApiUpdateStrategy::AlwaysUpdate,
                        initialized: false,
                        memo: Map::new(),
                        ..SManga::default()
                    },
                    SManga {
                        url: "/manga/two".to_owned(),
                        title: Some("Manga Two".to_owned()),
                        thumbnail_url: Some("https://img.test/2.jpg".to_owned()),
                        ..SManga::default()
                    },
                ],
                has_next_page: true,
            },
            latest_page: MangasPage {
                mangas: vec![SManga {
                    url: "/manga/latest".to_owned(),
                    title: Some("Latest Manga".to_owned()),
                    ..SManga::default()
                }],
                has_next_page: false,
            },
            search_page: MangasPage {
                mangas: vec![SManga {
                    url: "/manga/found".to_owned(),
                    title: Some("Found Manga".to_owned()),
                    ..SManga::default()
                }],
                has_next_page: false,
            },
            filters_list: sample_filters(),
            manga_detail: SManga {
                url: "/manga/one".to_owned(),
                title: Some("Manga One Renamed".to_owned()),
                thumbnail_url: Some("https://img.test/1-new.jpg".to_owned()),
                artist: Some("Artist Updated".to_owned()),
                author: None,
                description: Some("Full description".to_owned()),
                genre: Some("Action, Drama".to_owned()),
                status: 2,
                update_strategy: ApiUpdateStrategy::OnlyFetchOnce,
                initialized: true,
                memo: {
                    let mut m = Map::new();
                    m.insert("k".to_owned(), JsonValue::String("v".to_owned()));
                    m
                },
                ..SManga::default()
            },
            real_url: Some("https://example.test/manga/one".to_owned()),
            prefs: Mutex::new(sample_prefs()),
            last_search: Mutex::new(None),
        }
    }
}

fn sample_filters() -> Vec<Filter> {
    vec![
        Filter::Header {
            name: "Header".to_owned(),
        },
        Filter::Separator {
            name: "Sep".to_owned(),
        },
        Filter::Select {
            name: "Order".to_owned(),
            values: vec!["Popular".to_owned(), "Latest".to_owned()],
            default: 0,
        },
        Filter::Text {
            name: "Author".to_owned(),
            default: String::new(),
        },
        Filter::CheckBox {
            name: "Completed".to_owned(),
            default: false,
        },
        Filter::TriState {
            name: "Action".to_owned(),
            default: TriState::Ignore,
        },
        Filter::Sort {
            name: "Sort".to_owned(),
            values: vec!["Title".to_owned(), "Date".to_owned()],
            default: Some(SortSelection {
                index: 0,
                ascending: true,
            }),
        },
        Filter::Group {
            name: "Genres".to_owned(),
            filters: vec![
                Filter::CheckBox {
                    name: "Drama".to_owned(),
                    default: false,
                },
                Filter::TriState {
                    name: "Sci-Fi".to_owned(),
                    default: TriState::Ignore,
                },
            ],
        },
    ]
}

fn sample_prefs() -> Vec<Preference> {
    vec![
        Preference::SwitchPreference {
            key: Some("sw".to_owned()),
            title: Some("Switch".to_owned()),
            summary: None,
            visible: true,
            enabled: true,
            current_value: Some(false),
            default: false,
        },
        Preference::EditTextPreference {
            key: Some("mirror".to_owned()),
            title: Some("Mirror".to_owned()),
            summary: None,
            visible: true,
            enabled: false,
            current_value: Some("a".to_owned()),
            default: Some("a".to_owned()),
            dialog_title: None,
            dialog_message: None,
            text: None,
        },
        Preference::MultiSelectListPreference {
            key: Some("langs".to_owned()),
            title: Some("Langs".to_owned()),
            summary: None,
            visible: true,
            enabled: true,
            current_value: Some(vec!["en".to_owned()]),
            default: Some(vec!["en".to_owned()]),
            dialog_title: None,
            dialog_message: None,
            entries: vec!["English".to_owned(), "Japanese".to_owned()],
            entry_values: vec!["en".to_owned(), "ja".to_owned()],
        },
    ]
}

#[async_trait]
impl Source for FakeSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    async fn popular(&self, _page: i32) -> std::result::Result<MangasPage, SourceError> {
        Ok(self.popular_page.clone())
    }

    async fn latest(&self, _page: i32) -> std::result::Result<MangasPage, SourceError> {
        Ok(self.latest_page.clone())
    }

    async fn search(
        &self,
        page: i32,
        query: &str,
        filters: &[FilterChange],
    ) -> std::result::Result<MangasPage, SourceError> {
        *self.last_search.lock().unwrap() = Some((page, query.to_owned(), filters.to_vec()));
        Ok(self.search_page.clone())
    }

    async fn filters(&self) -> std::result::Result<Vec<Filter>, SourceError> {
        Ok(self.filters_list.clone())
    }

    async fn manga_update(
        &self,
        _manga: SManga,
        chapters: Vec<SChapter>,
        _details: bool,
        _chapters_requested: bool,
    ) -> std::result::Result<MangaUpdate, SourceError> {
        Ok(MangaUpdate {
            manga: self.manga_detail.clone(),
            chapters,
            related: None,
        })
    }

    async fn urls(
        &self,
        _manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> std::result::Result<(Option<String>, Vec<Option<String>>), SourceError> {
        Ok((self.real_url.clone(), vec![None; chapters.len()]))
    }

    async fn page_list(&self, _chapter: &SChapter) -> std::result::Result<Vec<Page>, SourceError> {
        Ok(Vec::new())
    }

    async fn image_url(&self, _page: &Page) -> std::result::Result<String, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn fetch_image(
        &self,
        _page: &Page,
        _progress: Option<ProgressTx>,
    ) -> std::result::Result<Fetched, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn fetch_thumbnail(&self, _url: &str) -> std::result::Result<Fetched, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn preferences(&self) -> std::result::Result<Vec<Preference>, SourceError> {
        Ok(self.prefs.lock().unwrap().clone())
    }

    async fn set_preference(
        &self,
        position: usize,
        value: PrefValue,
    ) -> std::result::Result<Vec<Preference>, SourceError> {
        let mut prefs = self.prefs.lock().unwrap();
        match (&mut prefs[position], value) {
            (Preference::SwitchPreference { current_value, .. }, PrefValue::Bool(v)) => {
                *current_value = Some(v);
            }
            (Preference::MultiSelectListPreference { current_value, .. }, PrefValue::Multi(v)) => {
                *current_value = Some(v);
            }
            _ => {}
        }
        Ok(prefs.clone())
    }
}

async fn setup_db() -> (crate::db::Database, Connection, i32) {
    let database = db::open(":memory:").await.unwrap();
    let conn = db::connect(&database).await.unwrap();
    conn.execute(
        "INSERT INTO useraccount (username, password) VALUES ('u1', 'hash')",
        (),
    )
    .await
    .unwrap();
    let mut rows = conn
        .query("SELECT id FROM useraccount WHERE username = 'u1'", ())
        .await
        .unwrap();
    let user_id =
        i32::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap();
    (database, conn, user_id)
}

async fn seed_extension_and_source(
    conn: &Connection,
    source_id: i64,
    pkg_name: &str,
    content_warning: i64,
) {
    conn.execute(
        "INSERT INTO extension (name, pkg_name, version_name, version_code, lang, extension_lib) \
         VALUES ('Ext', ?1, '1.0', 1, 'en', 'lib')",
        (pkg_name,),
    )
    .await
    .unwrap();
    let mut rows = conn
        .query("SELECT id FROM extension WHERE pkg_name = ?1", (pkg_name,))
        .await
        .unwrap();
    let ext_id = rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap();
    conn.execute(
        "INSERT INTO source (id, name, lang, extension, content_warning) \
         VALUES (?1, 'Src', 'en', ?2, ?3)",
        (source_id, ext_id, content_warning),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn get_manga_list_popular_latest_and_errors() {
    let (_db, conn, _user_id) = setup_db().await;
    let registry = SourceRegistry::new();
    let source = Arc::new(FakeSource::new(100, true, false));
    registry.register(100, HostSource::test(source));

    let err = get_manga_list(&conn, &registry, 100, 0, true)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Invalid(_)));

    let popular = get_manga_list(&conn, &registry, 100, 1, true)
        .await
        .unwrap();
    assert!(popular.has_next_page);
    assert_eq!(popular.manga_list.len(), 2);
    assert_eq!(popular.manga_list[0].title.as_ref(), "Manga One");
    assert_eq!(popular.manga_list[0].genre.as_ref(), ["Action", "Comedy"]);
    assert_eq!(popular.manga_list[0].status, MangaStatus::Ongoing);

    let latest = get_manga_list(&conn, &registry, 100, 1, false)
        .await
        .unwrap();
    assert!(!latest.has_next_page);
    assert_eq!(latest.manga_list.len(), 1);
    assert_eq!(latest.manga_list[0].title.as_ref(), "Latest Manga");

    let no_latest = Arc::new(FakeSource::new(101, false, false));
    registry.register(101, HostSource::test(no_latest));
    let err = get_manga_list(&conn, &registry, 101, 1, false)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Unsupported(_)));
}

#[tokio::test]
async fn insert_or_update_skips_in_library_non_local_manga() {
    let (_db, conn, user_id) = setup_db().await;
    let page1 = MangasPage {
        mangas: vec![SManga {
            url: "/m/1".to_owned(),
            title: Some("Original".to_owned()),
            author: Some("Auth1".to_owned()),
            ..SManga::default()
        }],
        has_next_page: false,
    };
    let ids = insert_or_update(&conn, 200, &page1).await.unwrap();
    assert_eq!(ids.len(), 1);
    let manga_id = ids[0];

    add_manga_to_library(&conn, user_id, manga_id)
        .await
        .unwrap();

    let page2 = MangasPage {
        mangas: vec![SManga {
            url: "/m/1".to_owned(),
            title: Some("Overwritten".to_owned()),
            ..SManga::default()
        }],
        has_next_page: false,
    };
    let ids2 = insert_or_update(&conn, 200, &page2).await.unwrap();
    assert_eq!(ids2, vec![manga_id]);

    let registry = SourceRegistry::new();
    conn.execute("UPDATE manga SET initialized = 1 WHERE id = ?", (manga_id,))
        .await
        .unwrap();
    let loaded = get_manga(&conn, &registry, manga_id, false).await.unwrap();
    assert_eq!(loaded.title.as_ref(), "Original");
}

#[tokio::test]
async fn get_manga_and_fetch_manga_update_database() {
    let (_db, conn, _user_id) = setup_db().await;
    let registry = SourceRegistry::new();
    let source = Arc::new(FakeSource::new(300, true, false));
    registry.register(300, HostSource::test(source));

    let list = get_manga_list(&conn, &registry, 300, 1, true)
        .await
        .unwrap();
    let manga_id = list.manga_list[0].id;

    let fetched = get_manga(&conn, &registry, manga_id, false).await.unwrap();
    assert!(fetched.fresh_data);
    assert!(fetched.initialized);
    assert_eq!(fetched.title.as_ref(), "Manga One Renamed");
    assert_eq!(fetched.artist.as_deref(), Some("Artist Updated"));
    assert_eq!(fetched.author.as_deref(), Some("Author A"));
    assert_eq!(fetched.status, MangaStatus::Completed);
    assert_eq!(fetched.update_strategy, UpdateStrategy::OnlyFetchOnce);
    assert_eq!(
        fetched.real_url.as_deref(),
        Some("https://example.test/manga/one")
    );
    assert_eq!(
        fetched.memo.as_deref().unwrap()["k"],
        JsonValue::String("v".to_owned())
    );

    let cached = get_manga(&conn, &registry, manga_id, false).await.unwrap();
    assert!(!cached.fresh_data);

    let missing = get_manga(&conn, &registry, 99999, false).await.unwrap_err();
    assert!(matches!(missing, Error::NotFound(_)));

    let empty_registry = SourceRegistry::new();
    let none = fetch_manga(&conn, &empty_registry, manga_id).await.unwrap();
    assert!(none.is_none());
}

#[tokio::test]
async fn get_manga_full_latest_and_unread_chapters() {
    let (_db, conn, user_id) = setup_db().await;
    let registry = SourceRegistry::new();
    let source = Arc::new(FakeSource::new(400, true, false));
    registry.register(400, HostSource::test(source));

    let list = get_manga_list(&conn, &registry, 400, 1, true)
        .await
        .unwrap();
    let manga_id = list.manga_list[0].id;
    conn.execute("UPDATE manga SET initialized = 1 WHERE id = ?", (manga_id,))
        .await
        .unwrap();

    conn.execute(
        "INSERT INTO chapter (url, name, source_order, manga, chapter_number) \
         VALUES ('/c/1', 'Ch 1', 1, ?1, 1.0), ('/c/2', 'Ch 2', 2, ?1, 2.0), ('/c/3', 'Ch 3', 3, ?1, 3.0)",
        (manga_id,),
    )
    .await
    .unwrap();
    let mut rows = conn
        .query("SELECT id FROM chapter WHERE url = '/c/1'", ())
        .await
        .unwrap();
    let ch1_id = rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap();
    conn.execute(
        "INSERT INTO chapteruser (chapter, user_id, read, is_downloaded) VALUES (?1, ?2, 1, 1)",
        (ch1_id, user_id),
    )
    .await
    .unwrap();

    let full = get_manga_full(&conn, &registry, user_id, manga_id, false)
        .await
        .unwrap();
    assert_eq!(full.chapter_count, Some(3));
    assert_eq!(full.unread_count, Some(2));
    assert_eq!(full.download_count, Some(1));
    assert_eq!(full.last_chapter_read.as_ref().unwrap().name, "Ch 1");

    let latest = get_latest_chapter(&conn, manga_id).await.unwrap().unwrap();
    assert_eq!(latest.name, "Ch 3");

    let unread = get_unread_chapters(&conn, user_id, manga_id).await.unwrap();
    assert_eq!(unread.len(), 2);
    assert_eq!(unread[0].name, "Ch 3");
    assert_eq!(unread[1].name, "Ch 2");
}

#[tokio::test]
async fn manga_meta_and_download_category_rules() {
    let (_db, conn, user_id) = setup_db().await;
    let page = MangasPage {
        mangas: vec![SManga {
            url: "/m/meta".to_owned(),
            title: Some("Meta Manga".to_owned()),
            ..SManga::default()
        }],
        has_next_page: false,
    };
    let manga_id = insert_or_update(&conn, 500, &page).await.unwrap()[0];

    modify_manga_meta(&conn, user_id, manga_id, "k1", "v1")
        .await
        .unwrap();
    modify_manga_meta(&conn, user_id, manga_id, "k1", "v2")
        .await
        .unwrap();
    let meta = get_manga_meta_map(&conn, user_id, manga_id).await.unwrap();
    assert_eq!(meta.get("k1").map(String::as_str), Some("v2"));

    let cat_inc = create_category(&conn, user_id, "Included").await.unwrap();
    update_category(
        &conn,
        user_id,
        cat_inc,
        None,
        None,
        None,
        Some(IncludeOrExclude::Include.value()),
    )
    .await
    .unwrap();
    let cat_exc = create_category(&conn, user_id, "Excluded").await.unwrap();
    update_category(
        &conn,
        user_id,
        cat_exc,
        None,
        None,
        None,
        Some(IncludeOrExclude::Exclude.value()),
    )
    .await
    .unwrap();

    assert!(
        !is_in_included_download_category(&conn, user_id, manga_id)
            .await
            .unwrap()
    );
    add_manga_to_category(&conn, user_id, manga_id, cat_inc)
        .await
        .unwrap();
    assert!(
        is_in_included_download_category(&conn, user_id, manga_id)
            .await
            .unwrap()
    );
    add_manga_to_category(&conn, user_id, manga_id, cat_exc)
        .await
        .unwrap();
    assert!(
        !is_in_included_download_category(&conn, user_id, manga_id)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn search_and_filter_conversion_and_cache() {
    let (_db, conn, _user_id) = setup_db().await;
    let registry = SourceRegistry::new();
    let source = Arc::new(FakeSource::new(600, true, false));
    registry.register(
        600,
        HostSource::test(std::sync::Arc::<FakeSource>::clone(&source)),
    );

    let cache = FilterCache::new();
    let filters = cache.get_filter_list(&registry, 600, false).await.unwrap();
    assert_eq!(filters.len(), 8);

    let updated = cache
        .set_filter(
            &registry,
            600,
            &[
                RawFilterChange {
                    position: 2,
                    state: "1".to_owned(),
                },
                RawFilterChange {
                    position: 3,
                    state: "Oda".to_owned(),
                },
                RawFilterChange {
                    position: 4,
                    state: "true".to_owned(),
                },
                RawFilterChange {
                    position: 5,
                    state: "2".to_owned(),
                },
                RawFilterChange {
                    position: 6,
                    state: r#"{"index":1,"ascending":false}"#.to_owned(),
                },
                RawFilterChange {
                    position: 7,
                    state: r#"{"position":1,"state":"1"}"#.to_owned(),
                },
            ],
        )
        .await
        .unwrap();
    assert!(matches!(updated[2], Filter::Select { default: 1, .. }));
    assert!(matches!(updated[4], Filter::CheckBox { default: true, .. }));
    assert!(matches!(
        updated[5],
        Filter::TriState {
            default: TriState::Exclude,
            ..
        }
    ));

    let res = source_filter(
        &conn,
        &registry,
        600,
        1,
        &FilterData {
            search_term: Some("hero".to_owned()),
            filter: Some(vec![RawFilterChange {
                position: 4,
                state: "false".to_owned(),
            }]),
        },
    )
    .await
    .unwrap();
    assert_eq!(res.manga_list.len(), 1);
    assert_eq!(res.manga_list[0].title.as_ref(), "Found Manga");
    let recorded = source.last_search.lock().unwrap().clone().unwrap();
    assert_eq!(recorded.0, 1);
    assert_eq!(recorded.1, "hero");
    assert_eq!(recorded.2.len(), 1);
    assert_eq!(recorded.2[0].check_box_state, Some(false));

    let err = convert_filter_changes(
        &filters,
        &[RawFilterChange {
            position: 4,
            state: "YES".to_owned(),
        }],
    )
    .unwrap_err();
    assert!(matches!(err, Error::Invalid(_)));
}

#[tokio::test]
async fn source_list_preferences_and_meta() {
    let (_db, conn, user_id) = setup_db().await;
    seed_extension_and_source(&conn, 700, "eu.kanade.test", 1).await;
    seed_extension_and_source(&conn, 701, "eu.kanade.safe", 0).await;

    let registry = SourceRegistry::new();
    registry.register(
        700,
        HostSource::test(Arc::new(FakeSource::new(700, true, true))),
    );

    let list = get_source_list(&conn, &registry).await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "700");
    assert!(list[0].is_nsfw);
    assert!(list[0].is_configurable);
    assert_eq!(list[0].icon_url, "/api/v1/extension/icon/eu.kanade.test");

    assert!(get_source(&conn, &registry, 700).await.unwrap().is_some());
    assert!(get_source(&conn, &registry, 701).await.unwrap().is_none());

    let prefs = get_source_preferences(&registry, 700).await.unwrap();
    assert_eq!(prefs.len(), 3);

    let updated = set_source_preference(&registry, 700, 0, "true")
        .await
        .unwrap();
    assert!(matches!(
        updated[0],
        Preference::SwitchPreference {
            current_value: Some(true),
            ..
        }
    ));

    let unchanged = set_source_preference(&registry, 700, 1, "ignored")
        .await
        .unwrap();
    assert!(matches!(
        unchanged[1],
        Preference::EditTextPreference {
            current_value: Some(ref value),
            ..
        } if value == "a"
    ));

    let multi = set_source_preference(&registry, 700, 2, r#"["en","ja"]"#)
        .await
        .unwrap();
    assert!(matches!(
        multi[2],
        Preference::MultiSelectListPreference {
            current_value: Some(ref values),
            ..
        } if values == &vec!["en".to_owned(), "ja".to_owned()]
    ));

    modify_source_meta(&conn, user_id, 700, "pin", "1")
        .await
        .unwrap();
    let maps = get_sources_meta_maps(&conn, user_id, &[700, 701])
        .await
        .unwrap();
    assert_eq!(maps[&700].get("pin").map(String::as_str), Some("1"));
    assert!(!maps.contains_key(&701));
}

#[test]
fn parse_preference_value_variants_and_errors() {
    let sw = Preference::SwitchPreference {
        key: Some("sw".to_owned()),
        title: None,
        summary: None,
        visible: true,
        enabled: true,
        current_value: None,
        default: false,
    };
    assert_eq!(
        parse_preference_value(&sw, "TRUE").unwrap(),
        PrefValue::Bool(true)
    );
    assert_eq!(
        parse_preference_value(&sw, "nope").unwrap(),
        PrefValue::Bool(false)
    );

    let cb = Preference::CheckBoxPreference {
        key: Some("cb".to_owned()),
        title: None,
        summary: None,
        visible: true,
        enabled: true,
        current_value: None,
        default: false,
    };
    assert_eq!(
        parse_preference_value(&cb, "true").unwrap(),
        PrefValue::Bool(true)
    );

    let edit = Preference::EditTextPreference {
        key: Some("et".to_owned()),
        title: None,
        summary: None,
        visible: true,
        enabled: true,
        current_value: None,
        default: None,
        dialog_title: None,
        dialog_message: None,
        text: None,
    };
    assert_eq!(
        parse_preference_value(&edit, "https://mirror.test").unwrap(),
        PrefValue::Text("https://mirror.test".to_owned())
    );

    let list = Preference::ListPreference {
        key: Some("lp".to_owned()),
        title: None,
        summary: None,
        visible: true,
        enabled: true,
        current_value: None,
        default: None,
        entries: vec!["A".to_owned()],
        entry_values: vec!["a".to_owned()],
    };
    assert_eq!(
        parse_preference_value(&list, "a").unwrap(),
        PrefValue::Text("a".to_owned())
    );

    let multi = Preference::MultiSelectListPreference {
        key: Some("ms".to_owned()),
        title: None,
        summary: None,
        visible: true,
        enabled: true,
        current_value: None,
        default: None,
        dialog_title: None,
        dialog_message: None,
        entries: vec!["A".to_owned(), "B".to_owned()],
        entry_values: vec!["a".to_owned(), "b".to_owned()],
    };
    assert_eq!(
        parse_preference_value(&multi, r#"["a","b"]"#).unwrap(),
        PrefValue::Multi(vec!["a".to_owned(), "b".to_owned()])
    );

    let err = parse_preference_value(&multi, "not-json").unwrap_err();
    assert!(matches!(err, Error::Invalid(_)));
}

#[tokio::test]
async fn modify_source_metas_batch_insert_and_update() {
    let (_db, conn, user_id) = setup_db().await;

    let empty: HashMap<i64, HashMap<String, String>> = HashMap::new();
    modify_source_metas(&conn, user_id, &empty).await.unwrap();

    let mut batch1 = HashMap::new();
    batch1.insert(
        710,
        HashMap::from([
            ("k1".to_owned(), "v1".to_owned()),
            ("k2".to_owned(), "v2".to_owned()),
        ]),
    );
    batch1.insert(711, HashMap::from([("k1".to_owned(), "x1".to_owned())]));
    modify_source_metas(&conn, user_id, &batch1).await.unwrap();

    let mut batch2 = HashMap::new();
    batch2.insert(
        710,
        HashMap::from([
            ("k1".to_owned(), "v1-updated".to_owned()),
            ("k3".to_owned(), "v3".to_owned()),
        ]),
    );
    modify_source_metas(&conn, user_id, &batch2).await.unwrap();

    let maps = get_sources_meta_maps(&conn, user_id, &[710, 711])
        .await
        .unwrap();
    assert_eq!(maps[&710].get("k1").map(String::as_str), Some("v1-updated"));
    assert_eq!(maps[&710].get("k2").map(String::as_str), Some("v2"));
    assert_eq!(maps[&710].get("k3").map(String::as_str), Some("v3"));
    assert_eq!(maps[&711].get("k1").map(String::as_str), Some("x1"));
}

#[tokio::test]
async fn filter_cache_cached_changes_accumulates_and_resets() {
    let registry = SourceRegistry::new();
    registry.register(
        610,
        HostSource::test(Arc::new(FakeSource::new(610, true, false))),
    );
    let cache = FilterCache::new();

    assert_eq!(cache.cached_changes(610), Vec::<FilterChange>::new());

    cache
        .set_filter(
            &registry,
            610,
            &[RawFilterChange {
                position: 3,
                state: "Oda".to_owned(),
            }],
        )
        .await
        .unwrap();
    cache
        .set_filter(
            &registry,
            610,
            &[RawFilterChange {
                position: 4,
                state: "true".to_owned(),
            }],
        )
        .await
        .unwrap();

    let changes = cache.cached_changes(610);
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].text_state.as_deref(), Some("Oda"));
    assert_eq!(changes[1].check_box_state, Some(true));
    assert_eq!(cache.cached_changes(611), Vec::<FilterChange>::new());

    cache.get_filter_list(&registry, 610, true).await.unwrap();
    assert_eq!(cache.cached_changes(610), Vec::<FilterChange>::new());
}

#[tokio::test]
async fn source_search_happy_and_unregistered_error() {
    let (_db, conn, _user_id) = setup_db().await;
    let registry = SourceRegistry::new();
    let source = Arc::new(FakeSource::new(620, true, false));
    registry.register(
        620,
        HostSource::test(std::sync::Arc::<FakeSource>::clone(&source)),
    );

    let filter = FilterChange {
        position: 3,
        text_state: Some("Kishimoto".to_owned()),
        ..FilterChange::default()
    };
    let page = source_search(
        &conn,
        &registry,
        620,
        "ninja",
        2,
        std::slice::from_ref(&filter),
    )
    .await
    .unwrap();
    assert!(!page.has_next_page);
    assert_eq!(page.manga_list.len(), 1);
    assert_eq!(page.manga_list[0].title.as_ref(), "Found Manga");

    let recorded = source.last_search.lock().unwrap().clone().unwrap();
    assert_eq!(recorded, (2, "ninja".to_owned(), vec![filter]));

    let err = source_search(&conn, &registry, 9999, "ninja", 1, &[])
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Source(_)));
}

#[test]
fn apply_filter_changes_updates_all_types() {
    let mut filters = sample_filters();
    let changes = vec![
        FilterChange {
            position: 0,
            ..FilterChange::default()
        },
        FilterChange {
            position: 1,
            ..FilterChange::default()
        },
        FilterChange {
            position: 2,
            select_state: Some(1),
            ..FilterChange::default()
        },
        FilterChange {
            position: 3,
            text_state: Some("Araki".to_owned()),
            ..FilterChange::default()
        },
        FilterChange {
            position: 4,
            check_box_state: Some(true),
            ..FilterChange::default()
        },
        FilterChange {
            position: 5,
            tri_state: Some(TriState::Include),
            ..FilterChange::default()
        },
        FilterChange {
            position: 6,
            sort_state: Some(SortSelection {
                index: 1,
                ascending: false,
            }),
            ..FilterChange::default()
        },
        FilterChange {
            position: 7,
            group_change: Some(Box::new(FilterChange {
                position: 0,
                check_box_state: Some(true),
                ..FilterChange::default()
            })),
            ..FilterChange::default()
        },
    ];
    apply_filter_changes(&mut filters, &changes).unwrap();

    assert!(matches!(filters[2], Filter::Select { default: 1, .. }));
    assert!(matches!(
        filters[3],
        Filter::Text { ref default, .. } if default == "Araki"
    ));
    assert!(matches!(filters[4], Filter::CheckBox { default: true, .. }));
    assert!(matches!(
        filters[5],
        Filter::TriState {
            default: TriState::Include,
            ..
        }
    ));
    assert!(matches!(
        filters[6],
        Filter::Sort {
            default: Some(SortSelection {
                index: 1,
                ascending: false
            }),
            ..
        }
    ));
    assert!(matches!(
        filters[7],
        Filter::Group { ref filters, .. }
            if matches!(filters[0], Filter::CheckBox { default: true, .. })
    ));
}

#[test]
fn apply_filter_changes_rejects_out_of_bounds() {
    let mut filters = sample_filters();

    let neg = apply_filter_changes(
        &mut filters,
        &[FilterChange {
            position: -1,
            ..FilterChange::default()
        }],
    )
    .unwrap_err();
    assert!(matches!(neg, Error::Invalid(_)));

    let oob = apply_filter_changes(
        &mut filters,
        &[FilterChange {
            position: 99,
            ..FilterChange::default()
        }],
    )
    .unwrap_err();
    assert!(matches!(oob, Error::Invalid(_)));

    let nested_oob = apply_filter_changes(
        &mut filters,
        &[FilterChange {
            position: 7,
            group_change: Some(Box::new(FilterChange {
                position: 5,
                check_box_state: Some(true),
                ..FilterChange::default()
            })),
            ..FilterChange::default()
        }],
    )
    .unwrap_err();
    assert!(matches!(nested_oob, Error::Invalid(_)));
}

#[tokio::test]
async fn process_entries_inserts_updates_and_handles_empty_page() {
    let (_db, conn, _user_id) = setup_db().await;

    let empty = MangasPage {
        mangas: Vec::new(),
        has_next_page: false,
    };
    let empty_res = process_entries(&conn, 800, &empty).await.unwrap();
    assert_eq!(empty_res.manga_list.len(), 0);
    assert!(!empty_res.has_next_page);

    let page1 = MangasPage {
        mangas: vec![SManga {
            url: "/p/1".to_owned(),
            title: Some("First".to_owned()),
            author: Some("Auth".to_owned()),
            ..SManga::default()
        }],
        has_next_page: true,
    };
    let res1 = process_entries(&conn, 800, &page1).await.unwrap();
    assert!(res1.has_next_page);
    assert_eq!(res1.manga_list.len(), 1);
    assert_eq!(res1.manga_list[0].title.as_ref(), "First");
    assert!(!res1.manga_list[0].fresh_data);
    let manga_id = res1.manga_list[0].id;

    let page2 = MangasPage {
        mangas: vec![SManga {
            url: "/p/1".to_owned(),
            title: Some("Updated".to_owned()),
            ..SManga::default()
        }],
        has_next_page: false,
    };
    let res2 = process_entries(&conn, 800, &page2).await.unwrap();
    assert!(!res2.has_next_page);
    assert_eq!(res2.manga_list[0].id, manga_id);
    assert_eq!(res2.manga_list[0].title.as_ref(), "Updated");
    assert_eq!(res2.manga_list[0].author.as_deref(), Some("Auth"));
}

#[tokio::test]
async fn fetch_manga_and_chapters_returns_ordered_chapters_and_not_found() {
    let (_db, conn, _user_id) = setup_db().await;
    let source = HostSource::test(Arc::new(FakeSource::new(810, true, false)));
    let page = MangasPage {
        mangas: vec![SManga {
            url: "/manga/one".to_owned(),
            title: Some("Manga One".to_owned()),
            ..SManga::default()
        }],
        has_next_page: false,
    };
    let manga_id = insert_or_update(&conn, 810, &page).await.unwrap()[0];
    conn.execute(
        "INSERT INTO chapter (url, name, source_order, manga, chapter_number) \
         VALUES ('/c/1', 'Ch 1', 1, ?1, 1.0), ('/c/2', 'Ch 2', 2, ?1, 2.0)",
        (manga_id,),
    )
    .await
    .unwrap();

    let update = fetch_manga_and_chapters(&conn, manga_id, &source, true, true)
        .await
        .unwrap();
    assert_eq!(update.manga.title.as_deref(), Some("Manga One Renamed"));
    assert_eq!(update.chapters.len(), 2);
    assert_eq!(update.chapters[0].name, "Ch 2");
    assert_eq!(update.chapters[1].name, "Ch 1");

    let err = fetch_manga_and_chapters(&conn, 99999, &source, true, false)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::NotFound(_)));
}

#[tokio::test]
async fn update_manga_details_merges_fields_and_not_found() {
    let (_db, conn, _user_id) = setup_db().await;
    let source = HostSource::test(Arc::new(FakeSource::new(820, true, false)));
    let page = MangasPage {
        mangas: vec![SManga {
            url: "/manga/one".to_owned(),
            title: Some("Keep Title".to_owned()),
            author: Some("Keep Author".to_owned()),
            thumbnail_url: Some("https://img.test/old.jpg".to_owned()),
            ..SManga::default()
        }],
        has_next_page: false,
    };
    let manga_id = insert_or_update(&conn, 820, &page).await.unwrap()[0];

    let partial = SManga {
        url: "/manga/one".to_owned(),
        title: Some(String::new()),
        artist: Some("New Artist".to_owned()),
        author: None,
        thumbnail_url: Some(String::new()),
        status: 2,
        update_strategy: ApiUpdateStrategy::OnlyFetchOnce,
        ..SManga::default()
    };
    let returned = update_manga_details(&conn, manga_id, &source, &partial)
        .await
        .unwrap();
    assert_eq!(returned.artist.as_deref(), Some("New Artist"));

    let registry = SourceRegistry::new();
    let loaded = get_manga(&conn, &registry, manga_id, false).await.unwrap();
    assert!(loaded.initialized);
    assert_eq!(loaded.title.as_ref(), "Keep Title");
    assert_eq!(loaded.author.as_deref(), Some("Keep Author"));
    assert_eq!(loaded.artist.as_deref(), Some("New Artist"));
    assert_eq!(loaded.status, MangaStatus::Completed);
    assert_eq!(
        loaded.real_url.as_deref(),
        Some("https://example.test/manga/one")
    );

    let err = update_manga_details(&conn, 99999, &source, &partial)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::NotFound(_)));
}

#[tokio::test]
async fn modify_mangas_metas_batch_insert_and_update() {
    let (_db, conn, user_id) = setup_db().await;
    let page = MangasPage {
        mangas: vec![
            SManga {
                url: "/mm/1".to_owned(),
                title: Some("M1".to_owned()),
                ..SManga::default()
            },
            SManga {
                url: "/mm/2".to_owned(),
                title: Some("M2".to_owned()),
                ..SManga::default()
            },
        ],
        has_next_page: false,
    };
    let ids = insert_or_update(&conn, 830, &page).await.unwrap();

    let empty: HashMap<i32, HashMap<String, String>> = HashMap::new();
    modify_mangas_metas(&conn, user_id, &empty).await.unwrap();

    let mut batch1 = HashMap::new();
    batch1.insert(
        ids[0],
        HashMap::from([
            ("a".to_owned(), "1".to_owned()),
            ("b".to_owned(), "2".to_owned()),
        ]),
    );
    batch1.insert(ids[1], HashMap::from([("a".to_owned(), "x".to_owned())]));
    modify_mangas_metas(&conn, user_id, &batch1).await.unwrap();

    let mut batch2 = HashMap::new();
    batch2.insert(
        ids[0],
        HashMap::from([
            ("a".to_owned(), "1-new".to_owned()),
            ("c".to_owned(), "3".to_owned()),
        ]),
    );
    modify_mangas_metas(&conn, user_id, &batch2).await.unwrap();

    let m0 = get_manga_meta_map(&conn, user_id, ids[0]).await.unwrap();
    let m1 = get_manga_meta_map(&conn, user_id, ids[1]).await.unwrap();
    assert_eq!(m0.get("a").map(String::as_str), Some("1-new"));
    assert_eq!(m0.get("b").map(String::as_str), Some("2"));
    assert_eq!(m0.get("c").map(String::as_str), Some("3"));
    assert_eq!(m1.get("a").map(String::as_str), Some("x"));
}
