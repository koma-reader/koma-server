use crate::koreader::models::SyncResult;
use crate::library::model::proxy_thumbnail_url;
use crate::opds::builder::internal::{link, untitled_link};
use crate::opds::builder::{FeedSettings, tr, tr_args};
use crate::opds::constants::{
    LINK_REL_ACQUISITION_OPEN_ACCESS, LINK_REL_ALTERNATE, LINK_REL_IMAGE, LINK_REL_IMAGE_THUMBNAIL,
    LINK_REL_PSE_STREAM, LINK_REL_SUBSECTION, TYPE_ATOM_XML_FEED_ACQUISITION, TYPE_IMAGE_JPEG,
};
use crate::opds::date::format_epoch_millis_for_opds;
use crate::opds::dto::{OpdsChapterListAcqEntry, OpdsMangaAcqEntry, OpdsMangaDetails};
use crate::opds::error::OpdsResult;
use crate::opds::i18n::FormatArg;
use crate::opds::locale::Locale;
use crate::opds::model::{
    OpdsAuthorXml, OpdsCategoryXml, OpdsContentXml, OpdsEntryXml, OpdsLinkXml, OpdsSummaryXml,
};
use crate::opds::repository::navigation::STATUS_TITLE_KEYS;
use crate::opds::strings::format_file_size_for_opds;

const LOCAL_SOURCE_LANG: &str = "localsourcelang";

pub struct EntryCtx<'a> {
    pub settings: &'a FeedSettings,
    pub base_url: &'a str,
    pub locale: &'a Locale,
}

#[derive(Clone)]
pub enum Progress {
    Local {
        last_page_read: i32,
        last_read_at: i64,
    },
    Remote {
        last_page_read: i32,
        last_read_at: i64,
        device: String,
    },
}

impl Progress {
    fn from_sync(sync: Option<&SyncResult>, chapter: &OpdsChapterListAcqEntry) -> Self {
        match sync {
            Some(result) if result.should_update => Self::remote(result),
            _ => Self::Local {
                last_page_read: chapter.last_page_read,
                last_read_at: chapter.last_read_at,
            },
        }
    }

    fn remote(result: &SyncResult) -> Self {
        Self::Remote {
            last_page_read: result.page_read,
            last_read_at: result.timestamp,
            device: result.device.clone(),
        }
    }

    fn last_page_read(&self) -> i32 {
        match self {
            Self::Local { last_page_read, .. } | Self::Remote { last_page_read, .. } => {
                *last_page_read
            }
        }
    }

    fn last_read_at(&self) -> i64 {
        match self {
            Self::Local { last_read_at, .. } | Self::Remote { last_read_at, .. } => *last_read_at,
        }
    }

    fn remote_device(&self) -> Option<&str> {
        match self {
            Self::Remote { device, .. } => Some(device),
            Self::Local { .. } => None,
        }
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags mirror the original builder parameters"
)]
#[derive(Clone, Copy)]
pub struct ChapterFlags {
    pub is_conflict: bool,
    pub is_list_entry: bool,
    pub add_manga_title: bool,
    pub has_acquisitions: bool,
}

#[must_use]
pub fn thumbnail_url(manga_id: i32) -> String {
    format!("{}?opds=true", proxy_thumbnail_url(manga_id))
}

#[must_use]
pub fn page_url(manga_id: i32, source_order: i32, page: &str) -> String {
    format!("/api/v1/manga/{manga_id}/chapter/{source_order}/page/{page}?opds=true")
}

fn manga_summary(entry: &OpdsMangaAcqEntry, locale: &Locale) -> OpdsResult<String> {
    let status_key = STATUS_TITLE_KEYS
        .iter()
        .find(|(id, _)| *id == entry.status)
        .map_or("manga_status_unknown", |(_, key)| *key);
    let status = tr(status_key, locale)?;
    let parts = [
        tr_args(
            "opds_manga_summary_status",
            locale,
            &[FormatArg::Str(&status)],
        )?,
        tr_args(
            "opds_manga_summary_source",
            locale,
            &[FormatArg::Str(&entry.source_name)],
        )?,
        tr_args(
            "opds_manga_summary_language",
            locale,
            &[FormatArg::Str(&entry.source_lang)],
        )?,
    ];
    Ok(parts.join(" | "))
}

pub fn manga_acq_entry(ctx: &EntryCtx<'_>, entry: &OpdsMangaAcqEntry) -> OpdsResult<OpdsEntryXml> {
    let locale = ctx.locale;
    let mut links = vec![link(
        LINK_REL_SUBSECTION,
        format!(
            "{}/series/{}/chapters?lang={}",
            ctx.base_url,
            entry.id,
            locale.language_tag()
        ),
        TYPE_ATOM_XML_FEED_ACQUISITION,
        entry.title.clone(),
    )];
    if let Some(url) = &entry.url {
        links.push(link(
            LINK_REL_ALTERNATE,
            url.clone(),
            "text/html",
            tr("opds_linktitle_view_on_web", locale)?,
        ));
    }
    if entry.thumbnail_url.is_some() {
        let thumbnail = thumbnail_url(entry.id);
        links.push(untitled_link(
            LINK_REL_IMAGE,
            thumbnail.clone(),
            TYPE_IMAGE_JPEG,
        ));
        links.push(untitled_link(
            LINK_REL_IMAGE_THUMBNAIL,
            thumbnail,
            TYPE_IMAGE_JPEG,
        ));
    }

    let summary_text = manga_summary(entry, locale)?;
    let language = (!matches!(
        entry.source_lang.as_str(),
        "all" | "other" | LOCAL_SOURCE_LANG
    ))
    .then(|| entry.source_lang.clone());
    let categories = entry
        .genres
        .iter()
        .filter(|genre| !genre.trim().is_empty())
        .map(|genre| OpdsCategoryXml::new(genre.to_lowercase().replace(' ', "_"), genre.clone()))
        .collect();

    Ok(OpdsEntryXml {
        id: format!("urn:suwayomi:manga:{}", entry.id),
        title: entry.title.clone(),
        updated: format_epoch_millis_for_opds(entry.last_fetched_at.saturating_mul(1000)),
        authors: entry
            .author
            .as_ref()
            .map(|author| vec![OpdsAuthorXml::new(author.clone())]),
        categories: Some(categories),
        summary: entry.description.as_ref().map(|_| OpdsSummaryXml {
            value: summary_text.clone(),
            ..OpdsSummaryXml::default()
        }),
        content: Some(
            OpdsContentXml::default().with_value(
                entry
                    .description
                    .clone()
                    .unwrap_or_else(|| summary_text.clone()),
            ),
        ),
        link: links,
        publisher: Some(entry.source_name.clone()),
        language,
        ..OpdsEntryXml::default()
    })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a Kotlin Float.toInt truncates the chapter number the same way"
)]
fn number_text(value: f32) -> String {
    if value.fract().abs() < f32::EPSILON {
        (value as i64).to_string()
    } else {
        value.to_string()
    }
}

fn resolve_chapter_title(
    name: &str,
    chapter_number: f32,
    source_order: i32,
    total_chapters: i64,
    locale: &Locale,
) -> OpdsResult<String> {
    let trimmed = name.trim();
    if !trimmed.is_empty() {
        return Ok(trimmed.to_owned());
    }
    if total_chapters <= 1 {
        return tr("opds_chapter_title_oneshot", locale);
    }
    let number = if chapter_number >= 0.0 {
        number_text(chapter_number)
    } else {
        source_order.to_string()
    };
    tr_args(
        "opds_chapter_title_fallback",
        locale,
        &[FormatArg::Str(&number)],
    )
}

fn stream_title(progress: &Progress, is_conflict: bool, locale: &Locale) -> OpdsResult<String> {
    let continuing = progress.last_page_read() > 0;
    match progress {
        _ if !is_conflict => tr(
            if continuing {
                "opds_linktitle_stream_pages_continue"
            } else {
                "opds_linktitle_stream_pages_start"
            },
            locale,
        ),
        Progress::Local { .. } => tr(
            if continuing {
                "opds_linktitle_stream_pages_continue_local"
            } else {
                "opds_linktitle_stream_pages_start_local"
            },
            locale,
        ),
        Progress::Remote { device, .. } => tr_args(
            if continuing {
                "opds_linktitle_stream_pages_continue_remote"
            } else {
                "opds_linktitle_stream_pages_start_remote"
            },
            locale,
            &[FormatArg::Str(device)],
        ),
    }
}

fn chapter_details(
    chapter: &OpdsChapterListAcqEntry,
    manga: &OpdsMangaDetails,
    chapter_name: &str,
    locale: &Locale,
    last_read_page: Option<i32>,
) -> OpdsResult<String> {
    let mut details = tr_args(
        "opds_chapter_details_base",
        locale,
        &[FormatArg::Str(&manga.title), FormatArg::Str(chapter_name)],
    )?;
    let scanlator = chapter
        .scanlator
        .as_deref()
        .filter(|name| !name.trim().is_empty());
    if let Some(name) = scanlator {
        details.push(' ');
        details.push_str(&tr_args(
            "opds_chapter_details_scanlator",
            locale,
            &[FormatArg::Str(name)],
        )?);
    }
    if chapter.page_count > 0 {
        details.push(' ');
        details.push_str(&tr_args(
            "opds_chapter_details_progress",
            locale,
            &[
                FormatArg::Int(last_read_page.unwrap_or(0)),
                FormatArg::Int(chapter.page_count),
            ],
        )?);
    }
    Ok(details)
}

fn chapter_links(
    ctx: &EntryCtx<'_>,
    chapter: &OpdsChapterListAcqEntry,
    manga: &OpdsMangaDetails,
    progress: &Progress,
    flags: ChapterFlags,
) -> OpdsResult<Vec<OpdsLinkXml>> {
    let locale = ctx.locale;
    let settings = ctx.settings;
    let last_read_page = (progress.last_page_read() > 0).then(|| progress.last_page_read() + 1);
    let mut links = Vec::new();
    if let Some(url) = &chapter.url {
        links.push(link(
            LINK_REL_ALTERNATE,
            url.clone(),
            "text/html",
            tr("opds_linktitle_view_on_web", locale)?,
        ));
    }
    if flags.has_acquisitions && chapter.downloaded {
        links.push(OpdsLinkXml {
            rel: LINK_REL_ACQUISITION_OPEN_ACCESS.to_owned(),
            href: format!(
                "/api/v1/chapter/{}/download?markAsRead={}&opds=true",
                chapter.id, settings.mark_as_read
            ),
            type_: Some(settings.cbz_mime.to_owned()),
            title: Some(tr("opds_linktitle_download_cbz", locale)?),
            length: chapter.cbz_file_size,
            ..OpdsLinkXml::default()
        });
    }
    if flags.has_acquisitions && chapter.page_count > 0 {
        let base_href = format!(
            "{}&updateProgress={}",
            page_url(manga.id, chapter.source_order, "{pageNumber}"),
            settings.page_progress
        );
        links.push(OpdsLinkXml {
            rel: LINK_REL_PSE_STREAM.to_owned(),
            href: base_href,
            type_: Some(TYPE_IMAGE_JPEG.to_owned()),
            title: Some(stream_title(progress, flags.is_conflict, locale)?),
            pse_count: Some(chapter.page_count),
            pse_last_read: last_read_page,
            pse_last_read_date: (progress.last_read_at() > 0).then(|| {
                format_epoch_millis_for_opds(progress.last_read_at().saturating_mul(1000))
            }),
            ..OpdsLinkXml::default()
        });
        if !flags.is_list_entry {
            links.push(OpdsLinkXml {
                rel: LINK_REL_IMAGE.to_owned(),
                href: page_url(manga.id, chapter.source_order, "0"),
                type_: Some(TYPE_IMAGE_JPEG.to_owned()),
                title: Some(tr("opds_linktitle_chapter_cover", locale)?),
                ..OpdsLinkXml::default()
            });
        }
    }
    if flags.is_list_entry {
        if manga.thumbnail_url.is_some() {
            let thumbnail = thumbnail_url(manga.id);
            links.push(untitled_link(
                LINK_REL_IMAGE,
                thumbnail.clone(),
                TYPE_IMAGE_JPEG,
            ));
            links.push(untitled_link(
                LINK_REL_IMAGE_THUMBNAIL,
                thumbnail,
                TYPE_IMAGE_JPEG,
            ));
        }
        links.push(link(
            LINK_REL_SUBSECTION,
            format!(
                "{}/series/{}/chapter/{}/metadata?lang={}",
                ctx.base_url,
                manga.id,
                chapter.source_order,
                locale.language_tag()
            ),
            TYPE_ATOM_XML_FEED_ACQUISITION,
            tr("opds_linktitle_view_chapter_details", locale)?,
        ));
    }
    Ok(links)
}

fn build_chapter_entry(
    ctx: &EntryCtx<'_>,
    chapter: &OpdsChapterListAcqEntry,
    manga: &OpdsMangaDetails,
    progress: &Progress,
    flags: ChapterFlags,
) -> OpdsResult<OpdsEntryXml> {
    let locale = ctx.locale;
    let conflict_device = progress.remote_device().filter(|_| flags.is_conflict);
    let mut prefix = String::from("[");
    prefix.push(if chapter.read && conflict_device.is_none() {
        '●'
    } else if progress.last_page_read() > 0 {
        '◐'
    } else {
        '○'
    });
    if chapter.downloaded {
        prefix.push('↧');
    }
    if flags.is_conflict {
        prefix.push('↮');
    }
    prefix.push(']');

    let chapter_name = resolve_chapter_title(
        &chapter.name,
        chapter.chapter_number,
        chapter.source_order,
        manga.total_chapters,
        locale,
    )?;
    let last_read_page = (progress.last_page_read() > 0).then(|| progress.last_page_read() + 1);
    let details = chapter_details(chapter, manga, &chapter_name, locale, last_read_page)?;
    let manga_part = if flags.add_manga_title {
        format!(" {}:", manga.title)
    } else {
        String::new()
    };
    let device_part = conflict_device.map_or_else(String::new, |device| format!(" ({device})"));
    let entry_title = format!("{prefix}{manga_part} {chapter_name}{device_part}");

    let mut id = format!("urn:suwayomi:chapter:{}", chapter.id);
    if conflict_device.is_some() {
        id.push_str(":remote");
    }
    let scanlator = chapter
        .scanlator
        .as_deref()
        .filter(|name| !name.trim().is_empty());
    let updated = format_epoch_millis_for_opds(
        chapter
            .upload_date
            .max(progress.last_read_at().saturating_mul(1000)),
    );

    Ok(OpdsEntryXml {
        id,
        title: entry_title,
        updated,
        authors: manga
            .author
            .as_ref()
            .map(|author| vec![OpdsAuthorXml::new(author.clone())]),
        contributors: scanlator.map(|name| vec![OpdsAuthorXml::new(name)]),
        content: Some(OpdsContentXml::default().with_value(details)),
        link: chapter_links(ctx, chapter, manga, progress, flags)?,
        extent: chapter
            .cbz_file_size
            .map(|size| format_file_size_for_opds(ctx.settings.binary_sizes, size, locale)),
        format: chapter
            .cbz_file_size
            .map(|_| ctx.settings.cbz_mime.to_owned()),
        issued: (chapter.upload_date > 0)
            .then(|| format_epoch_millis_for_opds(chapter.upload_date)),
        ..OpdsEntryXml::default()
    })
}

pub fn chapter_list_entry(
    ctx: &EntryCtx<'_>,
    chapter: &OpdsChapterListAcqEntry,
    manga: &OpdsMangaDetails,
    add_manga_title: bool,
    skip_metadata: bool,
    sync: Option<&SyncResult>,
) -> OpdsResult<OpdsEntryXml> {
    let is_conflict = sync.is_some_and(|result| result.is_conflict);
    build_chapter_entry(
        ctx,
        chapter,
        manga,
        &Progress::from_sync(sync, chapter),
        ChapterFlags {
            is_conflict,
            is_list_entry: true,
            add_manga_title,
            has_acquisitions: skip_metadata && !is_conflict,
        },
    )
}

pub fn chapter_metadata_entries(
    ctx: &EntryCtx<'_>,
    chapter: &OpdsChapterListAcqEntry,
    manga: &OpdsMangaDetails,
    sync: Option<&SyncResult>,
) -> OpdsResult<(OpdsEntryXml, Option<OpdsEntryXml>)> {
    let flags = |is_conflict| ChapterFlags {
        is_conflict,
        is_list_entry: false,
        add_manga_title: false,
        has_acquisitions: true,
    };
    match sync {
        Some(result) if result.is_conflict => {
            let local = build_chapter_entry(
                ctx,
                chapter,
                manga,
                &Progress::Local {
                    last_page_read: chapter.last_page_read,
                    last_read_at: chapter.last_read_at,
                },
                flags(true),
            )?;
            let remote =
                build_chapter_entry(ctx, chapter, manga, &Progress::remote(result), flags(true))?;
            Ok((local, Some(remote)))
        }
        _ => {
            let main = build_chapter_entry(
                ctx,
                chapter,
                manga,
                &Progress::from_sync(sync, chapter),
                flags(false),
            )?;
            Ok((main, None))
        }
    }
}
