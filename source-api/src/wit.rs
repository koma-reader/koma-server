use serde_json::{Map, Value};

#[must_use]
pub fn encode_memo(memo: &Map<String, Value>) -> Option<String> {
    (!memo.is_empty()).then(|| serde_json::to_string(memo).unwrap_or_default())
}

#[must_use]
pub fn decode_memo(memo: Option<&str>) -> Map<String, Value> {
    memo.filter(|text| !text.is_empty())
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default()
}

#[macro_export]
macro_rules! wit_common_conversions {
    ($wit:ident) => {
        $crate::wit_enum_conversions!(to_wit_strategy, from_wit_strategy, UpdateStrategy, $wit; AlwaysUpdate, OnlyFetchOnce);
        $crate::wit_enum_conversions!(to_wit_tri_state, from_wit_tri_state, TriState, $wit; Ignore, Include, Exclude);
        $crate::wit_records!($wit;
            SourceInfo { id, name, lang, supports_latest, is_configurable, display_name, base_url, home_url },
            Manifest { pkg, name, lang, version_code, content_warning; sources },
            Fetched { content_type, body },
            Urls { manga_url, chapter_urls },
            SortSelection { index, ascending },
        );
    };
}

#[macro_export]
macro_rules! wit_records {
    ($wit:ident; $($name:ident { $($field:ident),+ $(; $list:ident)? }),+ $(,)?) => {
        $(
            impl From<$wit::$name> for $crate::$name {
                fn from(value: $wit::$name) -> Self {
                    Self {
                        $($field: value.$field,)+
                        $($list: value.$list.into_iter().map(Into::into).collect(),)?
                    }
                }
            }

            impl From<$crate::$name> for $wit::$name {
                fn from(value: $crate::$name) -> Self {
                    Self {
                        $($field: value.$field,)+
                        $($list: value.$list.into_iter().map(Into::into).collect(),)?
                    }
                }
            }
        )+
    };
}

#[macro_export]
macro_rules! wit_preferences {
    ($convert:ident) => {
        $convert! {
            SwitchPreference => SwitchPref(BoolPreference),
            CheckBoxPreference => CheckBoxPref(BoolPreference),
            EditTextPreference => EditTextPref(EditTextPreference, dialog_title, dialog_message, text),
            ListPreference => ListPref(ListPreference, entries, entry_values),
            MultiSelectListPreference => MultiSelectListPref(MultiSelectListPreference, dialog_title, dialog_message, entries, entry_values),
        }
    };
}

#[macro_export]
macro_rules! wit_v3_conversions {
    ($manga:ty, $chapter:ty, $page:ty, $take:ident, $iter:ident) => {
        $crate::wit_records!(wit3;
            MangaRating { score, votes },
            ExternalLink { label, url, language },
            ExtraInfo { label, value },
            MangaStats { views, likes, followers },
            ChapterStats { views, likes },
            ChapterThumbnail { url, aspect_ratio },
            Page { index, url, image_url, music_key },
        );

        $crate::wit_enum_conversions!(to_wit_content_rating, from_wit_content_rating, ContentRating, wit3; Everyone, Teen, Mature, Adults);

        $crate::wit_enum_conversions!(to_wit_reading_mode, from_wit_reading_mode, ReadingMode, wit3; RightToLeft, LeftToRight, LongStrip);

        $crate::wit_enum_conversions!(to_wit_tracker, from_wit_tracker, MangaTracker, wit3; AniList, Bangumi, Comick, Hikka, Kitsu, MangaBaka, MangaUpdates, MyAnimeList, Shikimori, AnimePlanet, NovelUpdates);

        $crate::wit_scheduled_enum_conversions!(to_wit_content_access, from_wit_content_access, ContentAccess, wit3; Open, Unlocked, Locked; Scheduled(unlock_at_ms));

        pub(crate) fn from_wit_manga(manga: wit3::SManga) -> SManga {
            let trackers = manga
                .trackers
                .into_iter()
                .map(|entry| (from_wit_tracker(entry.tracker), entry.id))
                .collect();
            SManga {
                url: manga.url,
                title: manga.title,
                alt_titles: manga.alt_titles,
                thumbnail_url: manga.thumbnail_url,
                banner: manga.banner,
                artist: manga.artist,
                author: manga.author,
                description: manga.description,
                genre: manga.genre,
                genres: manga.genres,
                status: manga.status,
                language: manga.language,
                original_language: manga.original_language,
                content_rating: manga.content_rating.map(from_wit_content_rating),
                rating: manga.rating.map(Into::into),
                external_links: manga
                    .external_links
                    .into_iter()
                    .map(Into::into)
                    .collect(),
                extra_info: manga
                    .extra_info
                    .into_iter()
                    .map(Into::into)
                    .collect(),
                trackers,
                stats: manga.stats.into(),
                reading_mode: manga.reading_mode.map(from_wit_reading_mode),
                update_strategy: from_wit_strategy(manga.update_strategy),
                initialized: manga.initialized,
                memo: $crate::wit::decode_memo(manga.memo.as_deref()),
            }
        }

        pub(crate) fn to_wit_manga(manga: $manga) -> wit3::SManga {
            let memo = $crate::wit::encode_memo(&manga.memo);
            wit3::SManga {
                url: $take!(manga.url),
                title: $take!(manga.title),
                alt_titles: $take!(manga.alt_titles),
                thumbnail_url: $take!(manga.thumbnail_url),
                banner: $take!(manga.banner),
                artist: $take!(manga.artist),
                author: $take!(manga.author),
                description: $take!(manga.description),
                genre: $take!(manga.genre),
                genres: $take!(manga.genres),
                status: manga.status,
                language: $take!(manga.language),
                original_language: $take!(manga.original_language),
                content_rating: manga.content_rating.map(to_wit_content_rating),
                rating: manga.rating.map(Into::into),
                external_links: $take!(manga.external_links)
                    .into_iter()
                    .map(Into::into)
                    .collect(),
                extra_info: $take!(manga.extra_info)
                    .into_iter()
                    .map(Into::into)
                    .collect(),
                trackers: manga.trackers.$iter()
                    .map(|(tracker, tracker_id)| wit3::TrackerEntry {
                        tracker: to_wit_tracker(tracker.to_owned()),
                        id: $take!(tracker_id),
                    })
                    .collect(),
                stats: manga.stats.into(),
                reading_mode: manga.reading_mode.map(to_wit_reading_mode),
                update_strategy: to_wit_strategy(manga.update_strategy),
                initialized: manga.initialized,
                memo,
            }
        }

        pub(crate) fn from_wit_chapter(chapter: wit3::SChapter) -> SChapter {
            SChapter {
                url: chapter.url,
                name: chapter.name,
                thumbnail: chapter.thumbnail.map(Into::into),
                volume: chapter.volume,
                chapter_number: chapter.chapter_number,
                number: chapter.number,
                scanlator: chapter.scanlator,
                scanlators: chapter.scanlators,
                date_upload: chapter.date_upload,
                language: chapter.language,
                content_access: from_wit_content_access(chapter.content_access),
                note: chapter.note,
                stats: chapter.stats.into(),
                has_music: chapter.has_music,
                memo: $crate::wit::decode_memo(chapter.memo.as_deref()),
            }
        }

        pub(crate) fn to_wit_chapter(chapter: $chapter) -> wit3::SChapter {
            let memo = $crate::wit::encode_memo(&chapter.memo);
            wit3::SChapter {
                url: $take!(chapter.url),
                name: $take!(chapter.name),
                thumbnail: $take!(chapter.thumbnail).map(Into::into),
                volume: $take!(chapter.volume),
                chapter_number: chapter.chapter_number,
                number: $take!(chapter.number),
                scanlator: $take!(chapter.scanlator),
                scanlators: $take!(chapter.scanlators),
                date_upload: chapter.date_upload,
                language: $take!(chapter.language),
                content_access: to_wit_content_access(chapter.content_access),
                note: $take!(chapter.note),
                stats: chapter.stats.into(),
                has_music: chapter.has_music,
                memo,
            }
        }

        pub(crate) fn from_wit_page(page: wit3::Page) -> Page { page.into() }

        pub(crate) fn to_wit_page(page: $page) -> wit3::Page {
            wit3::Page {
                index: page.index,
                url: $take!(page.url),
                image_url: $take!(page.image_url),
                music_key: $take!(page.music_key),
            }
        }
    };
}
