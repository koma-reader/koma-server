pub(crate) use crate::wasm_shared::*;
use crate::{
    ContentAccess, ContentRating, MangaTracker, MangaUpdate, MangasPage, Page, ReadingMode,
    ResolvedResource, SChapter, SManga,
};

wasmtime::component::bindgen!({
    path: "../source-api/wit",
    world: "extension-v3",
    with: { "suwayomi:extension/types": crate::wasm_v2::suwayomi::extension::types },
    imports: { default: async },
    exports: { default: async },
});

pub(crate) use crate::wasm_v2::wit;
use suwayomi::extension::types_v3 as wit3;

macro_rules! clone_field {
    ($field:expr) => {
        $field.clone()
    };
}

suwayomi_source_api::wit_v3_conversions!(&SManga, &SChapter, &Page, clone_field, iter);

manga_results!(wit3, update => update.related.map(|items| items.into_iter().map(from_wit_manga).collect()));

pub(crate) fn from_wit_resolved_resource(resource: wit3::ResolvedResource) -> ResolvedResource {
    match resource {
        wit3::ResolvedResource::Manga(resolved) => ResolvedResource::Manga {
            manga: from_wit_manga(resolved.manga),
            chapter: resolved.chapter.map(from_wit_chapter),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChapterThumbnail, ExtraInfo};

    #[test]
    fn v3_update_preserves_nested_fields_and_related_presence() {
        let manga = SManga {
            trackers: [(MangaTracker::AniList, "42".to_owned())].into(),
            extra_info: vec![ExtraInfo {
                label: "Year".to_owned(),
                value: "2026".to_owned(),
            }],
            reading_mode: Some(ReadingMode::LongStrip),
            ..SManga::default()
        };
        let chapter = SChapter {
            thumbnail: Some(ChapterThumbnail {
                url: "/thumb".to_owned(),
                aspect_ratio: 1.5,
            }),
            content_access: ContentAccess::Scheduled { unlock_at_ms: 123 },
            has_music: true,
            ..SChapter::default()
        };
        for related in [None, Some(vec![]), Some(vec![manga.clone()])] {
            let update = from_wit_manga_update(wit3::MangaUpdate {
                manga: to_wit_manga(&manga),
                chapters: vec![to_wit_chapter(&chapter)],
                related: related
                    .as_ref()
                    .map(|items| items.iter().map(to_wit_manga).collect()),
            });
            assert_eq!(update.manga, manga);
            assert_eq!(update.chapters, std::slice::from_ref(&chapter));
            assert_eq!(update.related, related);
        }
    }
}
