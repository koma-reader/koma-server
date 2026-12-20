use quick_xml::escape::unescape;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;

use crate::storage::{Error, Result};

const TACHIYOMI_NAMESPACE: &str = "http://www.w3.org/2001/XMLSchema";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ComicInfo {
    pub title: Option<String>,
    pub series: Option<String>,
    pub number: Option<String>,
    pub volume: Option<String>,
    pub summary: Option<String>,
    pub writer: Option<String>,
    pub penciller: Option<String>,
    pub inker: Option<String>,
    pub colorist: Option<String>,
    pub letterer: Option<String>,
    pub cover_artist: Option<String>,
    pub translator: Option<String>,
    pub genre: Option<String>,
    pub tags: Option<String>,
    pub web: Option<String>,
    pub language_iso: Option<String>,
    pub manga: Option<String>,
    pub publishing_status: Option<String>,
    pub categories: Option<String>,
    pub day: Option<i32>,
    pub month: Option<i32>,
    pub year: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Series,
    Number,
    Volume,
    Summary,
    Writer,
    Penciller,
    Inker,
    Colorist,
    Letterer,
    CoverArtist,
    Translator,
    Genre,
    Tags,
    Web,
    LanguageIso,
    Manga,
    PublishingStatus,
    Categories,
    Day,
    Month,
    Year,
}

impl Field {
    const fn bit(self) -> u32 {
        1_u32 << (self as u32)
    }

    fn from_element(name: &str, namespace: &ResolveResult<'_>) -> Option<Self> {
        let unbound = matches!(namespace, ResolveResult::Unbound);
        let tachiyomi = matches!(
            namespace,
            ResolveResult::Bound(namespace) if namespace.0 == TACHIYOMI_NAMESPACE
        );
        match name {
            "Title" if unbound => Some(Self::Title),
            "Series" if unbound => Some(Self::Series),
            "Number" if unbound => Some(Self::Number),
            "Volume" if unbound => Some(Self::Volume),
            "Summary" if unbound => Some(Self::Summary),
            "Writer" if unbound => Some(Self::Writer),
            "Penciller" if unbound => Some(Self::Penciller),
            "Inker" if unbound => Some(Self::Inker),
            "Colorist" if unbound => Some(Self::Colorist),
            "Letterer" if unbound => Some(Self::Letterer),
            "CoverArtist" if unbound => Some(Self::CoverArtist),
            "Translator" if unbound => Some(Self::Translator),
            "Genre" if unbound => Some(Self::Genre),
            "Tags" if unbound => Some(Self::Tags),
            "Web" if unbound => Some(Self::Web),
            "LanguageISO" if unbound => Some(Self::LanguageIso),
            "Manga" if unbound => Some(Self::Manga),
            "Day" if unbound => Some(Self::Day),
            "Month" if unbound => Some(Self::Month),
            "Year" if unbound => Some(Self::Year),
            "PublishingStatusTachiyomi" if tachiyomi => Some(Self::PublishingStatus),
            "Categories" if tachiyomi => Some(Self::Categories),
            _ => None,
        }
    }
}

fn assign(comic_info: &mut ComicInfo, field: Field, text: String) -> Result<()> {
    let integer = |text: String| -> Result<i32> { Ok(text.trim().parse::<i32>()?) };
    match field {
        Field::Title => comic_info.title = Some(text),
        Field::Series => comic_info.series = Some(text),
        Field::Number => comic_info.number = Some(text),
        Field::Volume => comic_info.volume = Some(text),
        Field::Summary => comic_info.summary = Some(text),
        Field::Writer => comic_info.writer = Some(text),
        Field::Penciller => comic_info.penciller = Some(text),
        Field::Inker => comic_info.inker = Some(text),
        Field::Colorist => comic_info.colorist = Some(text),
        Field::Letterer => comic_info.letterer = Some(text),
        Field::CoverArtist => comic_info.cover_artist = Some(text),
        Field::Translator => comic_info.translator = Some(text),
        Field::Genre => comic_info.genre = Some(text),
        Field::Tags => comic_info.tags = Some(text),
        Field::Web => comic_info.web = Some(text),
        Field::LanguageIso => comic_info.language_iso = Some(text),
        Field::Manga => comic_info.manga = Some(text),
        Field::PublishingStatus => comic_info.publishing_status = Some(text),
        Field::Categories => comic_info.categories = Some(text),
        Field::Day => comic_info.day = Some(integer(text)?),
        Field::Month => comic_info.month = Some(integer(text)?),
        Field::Year => comic_info.year = Some(integer(text)?),
    }
    Ok(())
}

pub fn parse_comic_info(bytes: &[u8]) -> Result<ComicInfo> {
    let mut reader = NsReader::from_reader(bytes);
    reader.config_mut().trim_text(false);
    reader.config_mut().allow_dangling_amp = true;
    let mut comic_info = ComicInfo::default();
    let mut seen_mask = 0_u32;
    let mut depth = 0_usize;
    let mut root_seen = false;
    let mut current: Option<(Field, String)> = None;
    loop {
        let (namespace, event) = reader.read_resolved_event()?;
        match event {
            Event::Start(start) => {
                if current.is_some() {
                    return Err(Error::UnexpectedChildElement);
                }
                let local = start.local_name();
                let name = local.as_ref();
                if depth == 0 {
                    if root_seen
                        || name != "ComicInfo"
                        || !matches!(namespace, ResolveResult::Unbound)
                    {
                        return Err(Error::UnexpectedRootElement);
                    }
                    root_seen = true;
                    depth = 1;
                } else if depth == 1
                    && let Some(field) = Field::from_element(name, &namespace)
                {
                    if seen_mask & field.bit() != 0 {
                        return Err(Error::DuplicateChild);
                    }
                    seen_mask |= field.bit();
                    current = Some((field, String::new()));
                    depth = 2;
                } else if depth >= 1 {
                    depth += 1;
                }
            }
            Event::Empty(start) => {
                if current.is_some() {
                    return Err(Error::UnexpectedChildElement);
                }
                let local = start.local_name();
                let name = local.as_ref();
                if depth == 0 {
                    if root_seen
                        || name != "ComicInfo"
                        || !matches!(namespace, ResolveResult::Unbound)
                    {
                        return Err(Error::UnexpectedRootElement);
                    }
                    root_seen = true;
                } else if depth == 1
                    && let Some(field) = Field::from_element(name, &namespace)
                {
                    if seen_mask & field.bit() != 0 {
                        return Err(Error::DuplicateChild);
                    }
                    seen_mask |= field.bit();
                    assign(&mut comic_info, field, String::new())?;
                }
            }
            Event::End(_) => {
                if depth == 2
                    && let Some((field, text)) = current.take()
                {
                    assign(&mut comic_info, field, text)?;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Text(text) => {
                if let Some((_, value)) = current.as_mut() {
                    value.push_str(&unescape(&text).map_err(quick_xml::Error::from)?);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some((_, value)) = current.as_mut() {
                    let escaped = ["&", reference.as_ref(), ";"].concat();
                    value.push_str(&unescape(&escaped).map_err(quick_xml::Error::from)?);
                }
            }
            Event::CData(data) => {
                if let Some((_, value)) = current.as_mut() {
                    value.push_str(&data);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(comic_info)
}
