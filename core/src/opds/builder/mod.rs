pub mod entry;
pub mod facet;
pub mod internal;
pub mod prefetch;

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::{Arc, LazyLock};

use crate::db::Connection;

use crate::db;
use crate::graphql::api_track::koreader_runtime::DynTransportAdapter;
use crate::koreader::models::SyncResult;
use crate::koreader::service::KoreaderSync;
use crate::opds::builder::entry::{
    EntryCtx, chapter_list_entry, chapter_metadata_entries, manga_acq_entry, thumbnail_url,
};
use crate::opds::builder::internal::{FeedBuilder, FeedSpec, link, untitled_link};
use crate::opds::constants::{
    LINK_REL_IMAGE, LINK_REL_IMAGE_THUMBNAIL, LINK_REL_SORT_NEW, LINK_REL_SUBSECTION,
    TYPE_ATOM_XML_FEED_ACQUISITION, TYPE_ATOM_XML_FEED_NAVIGATION, TYPE_IMAGE_JPEG,
};
use crate::opds::controller::OpdsDeps;
use crate::opds::date::format_current_instant_for_opds;
use crate::opds::dto::{
    OpdsChapterListAcqEntry, OpdsMangaChapterAcqEntry, OpdsMangaDetails, OpdsMangaFilter,
    OpdsSearchCriteria, OpdsStatusNavEntry, PrimaryFilterType,
};
use crate::opds::error::{OpdsError, OpdsResult};
use crate::opds::i18n::{Bundle, FormatArg, I18nError, Localization};
use crate::opds::locale::Locale;
use crate::opds::model::{OpdsContentXml, OpdsEntryXml, OpdsFeedXml, OpdsLinkXml};
use crate::opds::repository::chapter::{self, ChapterListQuery};
use crate::opds::repository::manga;
use crate::opds::repository::navigation::{self, STATUS_TITLE_KEYS, language_display_name};
use crate::opds::repository::{setting_bool_from_raw, setting_i64_from_raw, setting_str_from_raw};
use crate::opds::strings::encode_for_opds_url;
use crate::opds::xml::serialize_feed;
use crate::update::update_manga_and_chapters;

pub const BASE_URL: &str = "/api/opds/v1.2";

pub fn localization() -> OpdsResult<&'static Localization> {
    static LOCALIZATION: LazyLock<Result<Localization, I18nError>> =
        LazyLock::new(Localization::initialize);
    LOCALIZATION
        .as_ref()
        .map_err(|error| OpdsError::Internal(error.to_string()))
}

pub fn tr(key: &str, locale: &Locale) -> OpdsResult<String> {
    localization()?
        .localized(key, locale)
        .map_err(|error| OpdsError::Internal(error.to_string()))
}

pub fn tr_args(key: &str, locale: &Locale, args: &[FormatArg<'_>]) -> OpdsResult<String> {
    localization()?
        .localized_args(key, locale, args)
        .map_err(|error| OpdsError::Internal(error.to_string()))
}

pub(crate) fn tr_bundle(bundle: &Bundle, key: &str) -> OpdsResult<String> {
    bundle
        .localized(key)
        .map_err(|error| OpdsError::Internal(error.to_string()))
}

pub(crate) fn tr_bundle_args(
    bundle: &Bundle,
    key: &str,
    args: &[FormatArg<'_>],
) -> OpdsResult<String> {
    bundle
        .localized_args(key, args)
        .map_err(|error| OpdsError::Internal(error.to_string()))
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent settings flags mirror the user settings keys"
)]
pub struct FeedSettings {
    pub user_id: i64,
    pub items_per_page: i64,
    pub skip_metadata: bool,
    pub cbz_mime: &'static str,
    pub mark_as_read: bool,
    pub page_progress: bool,
    pub binary_sizes: bool,
    pub show_only_unread: bool,
    pub show_only_downloaded: bool,
    pub chapter_sort_order: String,
}

fn cbz_mime_type(value: &str) -> OpdsResult<&'static str> {
    match value {
        "MODERN" => Ok("application/vnd.comicbook+zip"),
        "LEGACY" => Ok("application/x-cbz"),
        "COMPATIBLE" => Ok("application/zip"),
        other => Err(OpdsError::Internal(format!(
            "unknown cbz media type {other}"
        ))),
    }
}

async fn load_settings(conn: &Connection, user_id: i64) -> OpdsResult<FeedSettings> {
    let raw = crate::user::settings::load_all_raw(conn, user_id).await?;
    let mime = setting_str_from_raw(&raw, "opdsCbzMimetype")?;
    Ok(FeedSettings {
        user_id,
        items_per_page: setting_i64_from_raw(&raw, "opdsItemsPerPage")?,
        skip_metadata: setting_bool_from_raw(&raw, "opdsSkipChapterMetadataFeed")?,
        cbz_mime: cbz_mime_type(&mime)?,
        mark_as_read: setting_bool_from_raw(&raw, "opdsMarkAsReadOnDownload")?,
        page_progress: setting_bool_from_raw(&raw, "opdsEnablePageReadProgress")?,
        binary_sizes: setting_bool_from_raw(&raw, "opdsUseBinaryFileSizes")?,
        show_only_unread: setting_bool_from_raw(&raw, "opdsShowOnlyUnreadChapters")?,
        show_only_downloaded: setting_bool_from_raw(&raw, "opdsShowOnlyDownloadedChapters")?,
        chapter_sort_order: setting_str_from_raw(&raw, "opdsChapterSortOrder")?,
    })
}

pub struct Session {
    pub deps: OpdsDeps,
    pub conn: Connection,
    pub locale: Locale,
    pub lang_tag: String,
    pub bundle: &'static Bundle,
    pub settings: FeedSettings,
}

impl Session {
    pub async fn open(deps: &OpdsDeps, user_id: i64, locale: Locale) -> OpdsResult<Self> {
        let conn = db::connect(&deps.db).await?;
        let settings = load_settings(&conn, user_id).await?;
        let lang_tag = locale.language_tag();
        let bundle = localization()?.bundle(&locale);
        Ok(Self {
            deps: deps.clone(),
            conn,
            locale,
            lang_tag,
            bundle,
            settings,
        })
    }

    fn user_id(&self) -> i64 {
        self.settings.user_id
    }

    fn tr(&self, key: &str) -> OpdsResult<String> {
        tr_bundle(self.bundle, key)
    }

    fn tr_args(&self, key: &str, args: &[FormatArg<'_>]) -> OpdsResult<String> {
        tr_bundle_args(self.bundle, key, args)
    }

    fn entry_ctx(&self) -> EntryCtx<'_> {
        EntryCtx {
            settings: &self.settings,
            base_url: BASE_URL,
            locale: &self.locale,
            lang_tag: &self.lang_tag,
            bundle: self.bundle,
        }
    }

    fn spec(
        &self,
        id_path: &str,
        title: String,
        feed_type: &'static str,
        page_num: Option<i64>,
    ) -> FeedSpec<'_> {
        FeedSpec {
            base_url: BASE_URL,
            lang_tag: &self.lang_tag,
            bundle: self.bundle,
            id_path: id_path.to_owned(),
            title,
            feed_type,
            page_num,
            explicit_query_params: None,
            current_sort: None,
            current_filter: None,
            is_search_feed: false,
        }
    }
}

fn render(feed: &OpdsFeedXml) -> OpdsResult<String> {
    serialize_feed(feed).map_err(|error| OpdsError::Internal(error.message().to_owned()))
}

fn total_of<T>(items: &[T]) -> i64 {
    i64::try_from(items.len()).unwrap_or(i64::MAX)
}

fn paginate<T>(items: Vec<T>, per_page: i64, page_num: Option<i64>) -> Vec<T> {
    let Some(page) = page_num else {
        return items;
    };
    let skip = usize::try_from((page - 1).saturating_mul(per_page)).unwrap_or(usize::MAX);
    let take = usize::try_from(per_page).unwrap_or(0);
    items.into_iter().skip(skip).take(take).collect()
}

fn text_or<T: Display>(value: Option<&T>) -> String {
    value.map_or_else(|| String::from("null"), ToString::to_string)
}

async fn sync_results(
    session: &Session,
    chapter_ids: &[i32],
) -> OpdsResult<HashMap<i32, SyncResult>> {
    let runtime = &session.deps.koreader;
    let transport = DynTransportAdapter(Arc::clone(&runtime.transport));
    let service = KoreaderSync::new(
        &session.conn,
        &runtime.config,
        &transport,
        &runtime.downloads_root,
        &runtime.os_name,
    );
    Ok(service
        .check_and_pull_progress_batch(session.user_id(), chapter_ids)
        .await?)
}

async fn sync_result(session: &Session, chapter_id: i32) -> OpdsResult<Option<SyncResult>> {
    let runtime = &session.deps.koreader;
    let transport = DynTransportAdapter(Arc::clone(&runtime.transport));
    let service = KoreaderSync::new(
        &session.conn,
        &runtime.config,
        &transport,
        &runtime.downloads_root,
        &runtime.os_name,
    );
    Ok(service
        .check_and_pull_progress(session.user_id(), chapter_id)
        .await?)
}

async fn prepare_sync(
    session: &Session,
    chapters: &[OpdsChapterListAcqEntry],
) -> OpdsResult<(bool, HashMap<i32, SyncResult>)> {
    if !session.settings.skip_metadata {
        return Ok((false, HashMap::new()));
    }
    prefetch::prefetch_page_counts(&session.deps, chapters);
    let ids: Vec<i32> = chapters.iter().map(|chapter| chapter.id).collect();
    Ok((true, sync_results(session, &ids).await?))
}

fn apply_thumbnail(builder: &mut FeedBuilder<'_>, manga: &OpdsMangaDetails) {
    if manga.thumbnail_url.is_none() {
        return;
    }
    let url = thumbnail_url(manga.id);
    builder
        .links
        .push(untitled_link(LINK_REL_IMAGE, url.clone(), TYPE_IMAGE_JPEG));
    builder.links.push(untitled_link(
        LINK_REL_IMAGE_THUMBNAIL,
        url.clone(),
        TYPE_IMAGE_JPEG,
    ));
    builder.icon = Some(url);
}

fn not_found_feed(session: &Session, id_path: &str, title: String) -> OpdsResult<String> {
    let mut builder =
        FeedBuilder::new(session.spec(id_path, title, TYPE_ATOM_XML_FEED_ACQUISITION, None));
    builder.total_results = 0;
    render(&builder.build(session.settings.items_per_page)?)
}

async fn push_update_entries(
    session: &Session,
    builder: &mut FeedBuilder<'_>,
    items: &[OpdsMangaChapterAcqEntry],
) -> OpdsResult<()> {
    let (skip, sync) = if session.settings.skip_metadata {
        let chapters: Vec<OpdsChapterListAcqEntry> =
            items.iter().map(|item| item.chapter.clone()).collect();
        prepare_sync(session, &chapters).await?
    } else {
        (false, HashMap::new())
    };
    let ctx = session.entry_ctx();
    for item in items {
        builder.entries.push(chapter_list_entry(
            &ctx,
            &item.chapter,
            &item.manga,
            true,
            skip,
            sync.get(&item.chapter.id),
        )?);
    }
    Ok(())
}

pub fn root_feed(session: &Session) -> OpdsResult<String> {
    let tag = &session.lang_tag;
    let mut items = Vec::with_capacity(9);
    for (id, title_key, content_key, link_type) in [
        (
            "library/series",
            "opds_feeds_all_series_in_library_title",
            "opds_feeds_all_series_in_library_entry_content",
            TYPE_ATOM_XML_FEED_ACQUISITION,
        ),
        (
            "library/sources",
            "opds_feeds_library_sources_title",
            "opds_feeds_library_sources_entry_content",
            TYPE_ATOM_XML_FEED_NAVIGATION,
        ),
        (
            "library/categories",
            "opds_feeds_categories_title",
            "opds_feeds_categories_entry_content",
            TYPE_ATOM_XML_FEED_NAVIGATION,
        ),
        (
            "library/genres",
            "opds_feeds_genres_title",
            "opds_feeds_genres_entry_content",
            TYPE_ATOM_XML_FEED_NAVIGATION,
        ),
        (
            "library/statuses",
            "opds_feeds_status_title",
            "opds_feeds_status_entry_content",
            TYPE_ATOM_XML_FEED_NAVIGATION,
        ),
        (
            "library/languages",
            "opds_feeds_languages_title",
            "opds_feeds_languages_entry_content",
            TYPE_ATOM_XML_FEED_NAVIGATION,
        ),
        (
            "explore",
            "opds_feeds_explore_title",
            "opds_feeds_explore_entry_content",
            TYPE_ATOM_XML_FEED_NAVIGATION,
        ),
        (
            "library-updates",
            "opds_feeds_library_updates_title",
            "opds_feeds_library_updates_entry_content",
            TYPE_ATOM_XML_FEED_ACQUISITION,
        ),
        (
            "history",
            "opds_feeds_history_title",
            "opds_feeds_history_entry_content",
            TYPE_ATOM_XML_FEED_ACQUISITION,
        ),
    ] {
        items.push((
            id,
            session.tr(title_key)?,
            session.tr(content_key)?,
            link_type,
        ));
    }
    let mut builder = FeedBuilder::new(session.spec(
        "",
        session.tr("opds_feeds_root")?,
        TYPE_ATOM_XML_FEED_NAVIGATION,
        None,
    ));
    builder.total_results = total_of(&items);
    let updated = format_current_instant_for_opds();
    builder.entries = items
        .into_iter()
        .map(|(id, title, description, link_type)| OpdsEntryXml {
            id: format!("urn:suwayomi:navigation:root:{id}"),
            title: title.clone(),
            updated: updated.clone(),
            link: vec![OpdsLinkXml {
                rel: String::from(if id == "library-updates" {
                    LINK_REL_SORT_NEW
                } else {
                    LINK_REL_SUBSECTION
                }),
                href: format!("{BASE_URL}/{id}?lang={tag}"),
                type_: Some(link_type.to_owned()),
                title: Some(title),
                ..OpdsLinkXml::default()
            }],
            content: Some(OpdsContentXml::default().with_value(description)),
            ..OpdsEntryXml::default()
        })
        .collect();
    render(&builder.build(session.settings.items_per_page)?)
}

pub async fn history_feed(session: &Session, page_num: i64) -> OpdsResult<String> {
    let (items, total) = chapter::get_history(&session.conn, session.user_id(), page_num).await?;
    let title = tr("opds_feeds_history_title", &session.locale)?;
    let mut builder = FeedBuilder::new(session.spec(
        "history",
        title,
        TYPE_ATOM_XML_FEED_ACQUISITION,
        Some(page_num),
    ));
    builder.total_results = total;
    push_update_entries(session, &mut builder, &items).await?;
    render(&builder.build(session.settings.items_per_page)?)
}

pub async fn library_updates_feed(session: &Session, page_num: i64) -> OpdsResult<String> {
    let (items, total) =
        chapter::get_library_updates(&session.conn, session.user_id(), page_num).await?;
    let title = tr("opds_feeds_library_updates_title", &session.locale)?;
    let mut builder = FeedBuilder::new(session.spec(
        "library-updates",
        title,
        TYPE_ATOM_XML_FEED_ACQUISITION,
        Some(page_num),
    ));
    builder.total_results = total;
    push_update_entries(session, &mut builder, &items).await?;
    render(&builder.build(session.settings.items_per_page)?)
}

pub async fn search_feed(
    session: &Session,
    criteria: &OpdsSearchCriteria,
    page_num: i64,
) -> OpdsResult<String> {
    let (entries, total) =
        manga::find_manga_by_criteria(&session.conn, session.user_id(), criteria, page_num).await?;
    let query = [
        criteria
            .query
            .as_deref()
            .map(|value| format!("query={}", encode_for_opds_url(value))),
        criteria
            .author
            .as_deref()
            .map(|value| format!("author={}", encode_for_opds_url(value))),
        criteria
            .title
            .as_deref()
            .map(|value| format!("title={}", encode_for_opds_url(value))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("&");
    let mut builder = FeedBuilder::new(FeedSpec {
        explicit_query_params: Some(query),
        is_search_feed: true,
        ..session.spec(
            "library/series",
            tr("opds_feeds_search_results_title", &session.locale)?,
            TYPE_ATOM_XML_FEED_ACQUISITION,
            Some(page_num),
        )
    });
    builder.total_results = total;
    builder.search_terms.clone_from(&criteria.query);
    let ctx = session.entry_ctx();
    for manga in &entries {
        builder.entries.push(manga_acq_entry(&ctx, manga)?);
    }
    render(&builder.build(session.settings.items_per_page)?)
}

fn library_title(
    session: &Session,
    criteria: &OpdsMangaFilter,
    component: Option<String>,
) -> OpdsResult<String> {
    let locale = &session.locale;
    let (key, value) = match criteria.primary_filter {
        PrimaryFilterType::Source => (
            "opds_feeds_library_source_specific_title",
            component.unwrap_or_else(|| text_or(criteria.source_id.as_ref())),
        ),
        PrimaryFilterType::Category => (
            "opds_feeds_category_specific_title",
            component.unwrap_or_else(|| text_or(criteria.category_id.as_ref())),
        ),
        PrimaryFilterType::Genre => (
            "opds_feeds_genre_specific_title",
            component.unwrap_or_else(|| String::from("Unknown")),
        ),
        PrimaryFilterType::Status => {
            let status_name = match STATUS_TITLE_KEYS
                .iter()
                .find(|(id, _)| Some(*id) == criteria.status_id)
            {
                Some((_, key)) => Some(tr(key, locale)?),
                None => None,
            };
            (
                "opds_feeds_status_specific_title",
                status_name.unwrap_or_else(|| text_or(criteria.status_id.as_ref())),
            )
        }
        PrimaryFilterType::Language => (
            "opds_feeds_language_specific_title",
            language_display_name(criteria.lang_code.as_deref().unwrap_or("")),
        ),
        PrimaryFilterType::None => return tr("opds_feeds_all_series_in_library_title", locale),
    };
    tr_args(key, locale, &[FormatArg::Str(&value)])
}

fn library_id_path(criteria: &OpdsMangaFilter) -> String {
    match criteria.primary_filter {
        PrimaryFilterType::Source => format!("source/{}", text_or(criteria.source_id.as_ref())),
        PrimaryFilterType::Category => {
            format!("category/{}", text_or(criteria.category_id.as_ref()))
        }
        PrimaryFilterType::Genre => format!(
            "genre/{}",
            encode_for_opds_url(criteria.genre.as_deref().unwrap_or("null"))
        ),
        PrimaryFilterType::Status => format!("status/{}", text_or(criteria.status_id.as_ref())),
        PrimaryFilterType::Language => format!("language/{}", text_or(criteria.lang_code.as_ref())),
        PrimaryFilterType::None => String::from("library/series"),
    }
}

pub async fn library_feed(
    session: &Session,
    criteria: &OpdsMangaFilter,
    is_search: bool,
    page_num: i64,
) -> OpdsResult<String> {
    let result =
        manga::get_library_manga(&session.conn, session.user_id(), criteria, page_num).await?;
    let title = library_title(session, criteria, result.feed_title_component.clone())?;
    let mut builder = FeedBuilder::new(FeedSpec {
        explicit_query_params: Some(criteria.to_cross_filter_query_parameters()),
        current_sort: criteria.sort.clone(),
        current_filter: criteria.filter.clone(),
        is_search_feed: is_search,
        ..session.spec(
            &library_id_path(criteria),
            title,
            TYPE_ATOM_XML_FEED_ACQUISITION,
            Some(page_num),
        )
    });
    builder.total_results = result.total_count;
    builder.facets = facet::library_facets(
        &session.conn,
        session.user_id(),
        BASE_URL,
        &session.lang_tag,
        session.bundle,
        criteria,
    )
    .await?;
    let ctx = session.entry_ctx();
    for manga in &result.manga_entries {
        builder.entries.push(manga_acq_entry(&ctx, manga)?);
    }
    render(&builder.build(session.settings.items_per_page)?)
}

struct NavRow {
    entry_id: String,
    title: String,
    content_key: &'static str,
    href: String,
    count: Option<i64>,
}

fn nav_feed(
    session: &Session,
    id_path: &str,
    title: String,
    feed_type: &'static str,
    page_num: i64,
    total: i64,
    rows: Vec<NavRow>,
) -> OpdsResult<String> {
    let mut builder = FeedBuilder::new(session.spec(id_path, title, feed_type, Some(page_num)));
    builder.total_results = total;
    let updated = format_current_instant_for_opds();
    for row in rows {
        let content = session.tr_args(row.content_key, &[FormatArg::Str(&row.title)])?;
        builder.entries.push(OpdsEntryXml {
            id: row.entry_id,
            title: row.title.clone(),
            updated: updated.clone(),
            content: Some(OpdsContentXml::default().with_value(content)),
            link: vec![OpdsLinkXml {
                thr_count: row
                    .count
                    .map(|count| i32::try_from(count).unwrap_or(i32::MAX)),
                ..link(
                    LINK_REL_SUBSECTION,
                    row.href,
                    TYPE_ATOM_XML_FEED_ACQUISITION,
                    row.title,
                )
            }],
            ..OpdsEntryXml::default()
        });
    }
    render(&builder.build(session.settings.items_per_page)?)
}

pub async fn explore_sources_feed(
    session: &Session,
    page_num: i64,
    include_nsfw: bool,
) -> OpdsResult<String> {
    let (sources, total) =
        navigation::get_explore_sources(&session.conn, session.user_id(), page_num, include_nsfw)
            .await?;
    let tag = &session.lang_tag;
    let rows = sources
        .into_iter()
        .map(|source| NavRow {
            entry_id: format!("urn:suwayomi:navigation:sources:{}", source.id),
            href: format!(
                "{BASE_URL}/explore/source/{}?sort=popular&lang={tag}",
                source.id
            ),
            title: source.name,
            content_key: "opds_feeds_source_specific_popular_title",
            count: None,
        })
        .collect();
    let title = session.tr("opds_feeds_sources_title")?;
    nav_feed(
        session,
        "explore",
        title,
        TYPE_ATOM_XML_FEED_NAVIGATION,
        page_num,
        total,
        rows,
    )
}

pub async fn library_sources_feed(session: &Session, page_num: i64) -> OpdsResult<String> {
    let (sources, total) = navigation::get_library_sources(
        &session.conn,
        session.user_id(),
        Some(page_num),
        &OpdsMangaFilter::default(),
    )
    .await?;
    let tag = &session.lang_tag;
    let rows = sources
        .into_iter()
        .map(|source| NavRow {
            entry_id: format!("urn:suwayomi:navigation:library:sources:{}", source.id),
            href: format!("{BASE_URL}/source/{}?lang={tag}", source.id),
            title: source.name,
            content_key: "opds_feeds_library_source_specific_title",
            count: source.manga_count,
        })
        .collect();
    let title = session.tr("opds_feeds_library_sources_title")?;
    nav_feed(
        session,
        "library/sources",
        title,
        TYPE_ATOM_XML_FEED_NAVIGATION,
        page_num,
        total,
        rows,
    )
}

pub async fn categories_feed(session: &Session, page_num: i64) -> OpdsResult<String> {
    let (categories, total) = navigation::get_categories(
        &session.conn,
        session.user_id(),
        Some(page_num),
        &OpdsMangaFilter::default(),
    )
    .await?;
    let tag = &session.lang_tag;
    let rows = categories
        .into_iter()
        .map(|category| NavRow {
            entry_id: format!("urn:suwayomi:navigation:categories:{}", category.id),
            href: format!("{BASE_URL}/category/{}?lang={tag}", category.id),
            title: category.name,
            content_key: "opds_feeds_category_specific_title",
            count: Some(category.manga_count),
        })
        .collect();
    let title = session.tr("opds_feeds_categories_title")?;
    nav_feed(
        session,
        "library/categories",
        title,
        TYPE_ATOM_XML_FEED_NAVIGATION,
        page_num,
        total,
        rows,
    )
}

pub async fn genres_feed(session: &Session, page_num: i64) -> OpdsResult<String> {
    let (genres, total) = navigation::get_genres(
        &session.conn,
        session.user_id(),
        Some(page_num),
        &OpdsMangaFilter::default(),
    )
    .await?;
    let tag = &session.lang_tag;
    let rows = genres
        .into_iter()
        .map(|genre| NavRow {
            entry_id: format!("urn:suwayomi:navigation:genres:{}", genre.id),
            href: format!("{BASE_URL}/genre/{}?lang={tag}", genre.id),
            title: genre.title,
            content_key: "opds_feeds_genre_specific_title",
            count: Some(genre.manga_count),
        })
        .collect();
    let title = session.tr("opds_feeds_genres_title")?;
    nav_feed(
        session,
        "library/genres",
        title,
        TYPE_ATOM_XML_FEED_NAVIGATION,
        page_num,
        total,
        rows,
    )
}

async fn status_entries(
    session: &Session,
    page_num: i64,
) -> OpdsResult<(Vec<OpdsStatusNavEntry>, i64)> {
    let counts = navigation::get_status_counts(
        &session.conn,
        session.user_id(),
        &OpdsMangaFilter::default(),
    )
    .await?;
    let mut entries = Vec::new();
    for (id, key) in STATUS_TITLE_KEYS {
        entries.push(OpdsStatusNavEntry {
            id,
            title: tr(key, &session.locale)?,
            manga_count: counts.get(&id).copied().unwrap_or(0),
        });
    }
    let total = total_of(&entries);
    Ok((
        paginate(entries, session.settings.items_per_page, Some(page_num)),
        total,
    ))
}

pub async fn statuses_feed(session: &Session, page_num: i64) -> OpdsResult<String> {
    let (statuses, total) = status_entries(session, page_num).await?;
    let tag = &session.lang_tag;
    let rows = statuses
        .into_iter()
        .map(|status| NavRow {
            entry_id: format!("urn:suwayomi:navigation:status:{}", status.id),
            href: format!("{BASE_URL}/status/{}?lang={tag}", status.id),
            title: status.title,
            content_key: "opds_feeds_status_specific_title",
            count: Some(status.manga_count),
        })
        .collect();
    let title = session.tr("opds_feeds_status_title")?;
    nav_feed(
        session,
        "library/statuses",
        title,
        TYPE_ATOM_XML_FEED_NAVIGATION,
        page_num,
        total,
        rows,
    )
}

pub async fn languages_feed(session: &Session, page_num: i64) -> OpdsResult<String> {
    let (languages, total) = navigation::get_content_languages(
        &session.conn,
        session.user_id(),
        Some(page_num),
        &OpdsMangaFilter::default(),
    )
    .await?;
    let tag = &session.lang_tag;
    let rows = languages
        .into_iter()
        .map(|language| NavRow {
            entry_id: format!("urn:suwayomi:navigation:language:{}", language.id),
            href: format!("{BASE_URL}/language/{}?lang={tag}", language.id),
            title: language.title,
            content_key: "opds_feeds_language_specific_title",
            count: Some(language.manga_count),
        })
        .collect();
    let title = session.tr("opds_feeds_languages_title")?;
    nav_feed(
        session,
        "library/languages",
        title,
        TYPE_ATOM_XML_FEED_NAVIGATION,
        page_num,
        total,
        rows,
    )
}

pub async fn explore_source_feed(
    session: &Session,
    source_id: i64,
    page_num: i64,
    sort: &str,
    include_nsfw: bool,
) -> OpdsResult<String> {
    let (entries, has_next) = manga::get_manga_by_source(
        &session.conn,
        &session.deps.registry,
        session.user_id(),
        source_id,
        page_num,
        sort,
        include_nsfw,
    )
    .await?;
    let details = navigation::get_source_details(&session.conn, source_id).await?;
    let source_name = details
        .as_ref()
        .map_or_else(|| source_id.to_string(), |(name, _)| name.clone());
    let key = if sort == "latest" {
        "opds_feeds_source_specific_latest_title"
    } else {
        "opds_feeds_source_specific_popular_title"
    };
    let title = tr_args(key, &session.locale, &[FormatArg::Str(&source_name)])?;
    let per_page = session.settings.items_per_page;
    let mut builder = FeedBuilder::new(FeedSpec {
        current_sort: Some(sort.to_owned()),
        ..session.spec(
            &format!("explore/source/{source_id}"),
            title,
            TYPE_ATOM_XML_FEED_ACQUISITION,
            Some(page_num),
        )
    });
    builder.total_results = if has_next {
        page_num * per_page + 1
    } else {
        page_num * per_page
    };
    builder.is_last_page_known = !has_next;
    builder.icon = details.map(|(_, icon)| icon);
    builder.facets = facet::source_sort_facets(
        &format!("{BASE_URL}/explore/source/{source_id}"),
        &session.lang_tag,
        session.bundle,
        sort,
    )?;
    let ctx = session.entry_ctx();
    for manga in &entries {
        builder.entries.push(manga_acq_entry(&ctx, manga)?);
    }
    render(&builder.build(per_page)?)
}

fn chapter_sort(session: &Session, sort: Option<&str>) -> (&'static str, bool) {
    match sort.map(str::to_lowercase).as_deref() {
        Some("asc" | "number_asc") => ("c.source_order", false),
        Some("desc" | "number_desc") => ("c.source_order", true),
        Some("date_asc") => ("c.date_upload", false),
        Some("date_desc") => ("c.date_upload", true),
        _ => (
            "c.source_order",
            session.settings.chapter_sort_order == "DESC",
        ),
    }
}

pub async fn series_chapters_feed(
    session: &Session,
    manga_id: i32,
    page_num: i64,
    sort: Option<&str>,
    filter: Option<&str>,
) -> OpdsResult<String> {
    let user_id = session.user_id();
    let id_path = format!("series/{manga_id}/chapters");
    let Some(manga) = manga::get_manga_details(&session.conn, manga_id).await? else {
        let title = tr_args(
            "opds_error_manga_not_found",
            &session.locale,
            &[FormatArg::Int(manga_id)],
        )?;
        return not_found_feed(session, &id_path, title);
    };
    let (column, descending) = chapter_sort(session, sort);
    let current_filter = match filter {
        Some(value) => value.to_lowercase(),
        None if session.settings.show_only_unread => String::from("unread"),
        None => String::from("all"),
    };
    let query = ChapterListQuery {
        manga_id,
        column,
        descending,
        filter: &current_filter,
        page_num,
        items_per_page: Some(session.settings.items_per_page),
        only_downloaded: Some(session.settings.show_only_downloaded),
    };
    let (mut chapters, mut total) =
        chapter::get_chapters_for_manga(&session.conn, &session.deps.download, user_id, &query)
            .await?;
    if chapters.is_empty()
        && total == 0
        && update_manga_and_chapters(
            &session.conn,
            &session.deps.registry,
            manga_id,
            false,
            true,
            None,
        )
        .await
        .is_ok()
    {
        (chapters, total) =
            chapter::get_chapters_for_manga(&session.conn, &session.deps.download, user_id, &query)
                .await?;
    }

    let actual_sort = sort.map_or_else(
        || {
            let prefix = if column == "c.source_order" {
                "number"
            } else {
                "date"
            };
            let suffix = if descending { "desc" } else { "asc" };
            format!("{prefix}_{suffix}")
        },
        str::to_owned,
    );
    let filter_counts =
        chapter::get_chapter_filter_counts(&session.conn, user_id, manga_id).await?;
    let title = tr_args(
        "opds_feeds_manga_chapters",
        &session.locale,
        &[FormatArg::Str(&manga.title)],
    )?;
    let mut builder = FeedBuilder::new(FeedSpec {
        current_sort: Some(actual_sort.clone()),
        current_filter: Some(current_filter.clone()),
        ..session.spec(
            &id_path,
            title,
            TYPE_ATOM_XML_FEED_ACQUISITION,
            Some(page_num),
        )
    });
    builder.total_results = total;
    apply_thumbnail(&mut builder, &manga);
    builder.facets = facet::chapter_facets(
        &format!("{BASE_URL}/{id_path}"),
        &session.lang_tag,
        session.bundle,
        &actual_sort,
        &current_filter,
        &filter_counts,
    )?;
    let (skip, sync) = prepare_sync(session, &chapters).await?;
    let ctx = session.entry_ctx();
    for chapter in &chapters {
        builder.entries.push(chapter_list_entry(
            &ctx,
            chapter,
            &manga,
            false,
            skip,
            sync.get(&chapter.id),
        )?);
    }
    render(&builder.build(session.settings.items_per_page)?)
}

pub async fn chapter_metadata_feed(
    session: &Session,
    manga_id: i32,
    chapter_source_order: i32,
) -> OpdsResult<String> {
    let fallback_path = format!("series/{manga_id}/chapter/{chapter_source_order}/metadata");
    let Some(manga) = manga::get_manga_details(&session.conn, manga_id).await? else {
        let title = tr_args(
            "opds_error_manga_not_found",
            &session.locale,
            &[FormatArg::Int(manga_id)],
        )?;
        return not_found_feed(session, &fallback_path, title);
    };
    let Some(chapter) = chapter::get_chapter_details_for_metadata_feed(
        &session.conn,
        &session.deps.download,
        &session.deps.registry,
        session.user_id(),
        manga_id,
        chapter_source_order,
    )
    .await?
    else {
        let title = tr_args(
            "opds_error_chapter_not_found",
            &session.locale,
            &[FormatArg::Int(chapter_source_order)],
        )?;
        return not_found_feed(session, &fallback_path, title);
    };
    let id_path = format!(
        "series/{manga_id}/chapter/{}/metadata",
        chapter.source_order
    );
    let title = tr_args(
        "opds_feeds_chapter_details",
        &session.locale,
        &[FormatArg::Str(&manga.title), FormatArg::Str(&chapter.name)],
    )?;
    let mut builder =
        FeedBuilder::new(session.spec(&id_path, title, TYPE_ATOM_XML_FEED_ACQUISITION, None));
    apply_thumbnail(&mut builder, &manga);
    let sync = sync_result(session, chapter.id).await?;
    let (primary, conflict) =
        chapter_metadata_entries(&session.entry_ctx(), &chapter, &manga, sync.as_ref())?;
    builder.entries.push(primary);
    builder.total_results = match conflict {
        Some(remote) => {
            builder.entries.push(remote);
            2
        }
        None => 1,
    };
    render(&builder.build(session.settings.items_per_page)?)
}
