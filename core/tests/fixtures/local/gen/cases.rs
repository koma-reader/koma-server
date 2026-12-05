pub struct ExpectedManga {
    pub title: &'static str,
    pub url: &'static str,
    pub thumbnail: Option<&'static str>,
    pub author: Option<&'static str>,
    pub artist: Option<&'static str>,
    pub description: Option<&'static str>,
    pub genre: Option<&'static str>,
    pub status: i32,
}

pub struct SearchCase {
    pub name: &'static str,
    pub filter: &'static str,
    pub query: &'static str,
    pub has_next_page: bool,
    pub mangas: &'static [ExpectedManga],
}

pub const SEARCH_CASES: &[SearchCase] = &[
    SearchCase { name: "popular_asc", filter: "popular_asc", query: "", has_next_page: false, mangas: &[ExpectedManga { title: "ALPHA 1", url: "ALPHA 1", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "alpha 10", url: "alpha 10", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Alpha 2", url: "Alpha 2", thumbnail: Some("Alpha 2/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Archive Meta", url: "Archive Meta", thumbnail: Some("Archive Meta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Cover Edge", url: "Cover Edge", thumbnail: Some("Cover Edge/cover"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Cover Update", url: "Cover Update", thumbnail: Some("Cover Update/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Empty Manga", url: "Empty Manga", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Epub", url: "Epub", thumbnail: Some("Epub/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Fixture A", url: "Fixture A", thumbnail: Some("Fixture A/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Fixture B", url: "Fixture B", thumbnail: Some("Fixture B/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Format", url: "Format", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Invalid JSON", url: "Invalid JSON", thumbnail: Some("Invalid JSON/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Legacy", url: "Legacy", thumbnail: Some("Legacy/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Metadata", url: "Metadata", thumbnail: Some("Metadata/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Mixed Pages", url: "Mixed Pages", thumbnail: Some("Mixed Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Noxml", url: "Noxml", thumbnail: Some("Noxml/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Rar", url: "Rar", thumbnail: Some("Rar/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", url: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", thumbnail: Some("Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Zeta", url: "Zeta", thumbnail: Some("Zeta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Zip Pages", url: "Zip Pages", thumbnail: Some("Zip Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }] },
    SearchCase { name: "latest_update", filter: "latest", query: "", has_next_page: false, mangas: &[ExpectedManga { title: "alpha 10", url: "alpha 10", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Rar", url: "Rar", thumbnail: Some("Rar/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Format", url: "Format", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Fixture B", url: "Fixture B", thumbnail: Some("Fixture B/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Fixture A", url: "Fixture A", thumbnail: Some("Fixture A/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Empty Manga", url: "Empty Manga", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Cover Edge", url: "Cover Edge", thumbnail: Some("Cover Edge/cover"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "ALPHA 1", url: "ALPHA 1", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Alpha 2", url: "Alpha 2", thumbnail: Some("Alpha 2/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Archive Meta", url: "Archive Meta", thumbnail: Some("Archive Meta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Cover Update", url: "Cover Update", thumbnail: Some("Cover Update/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Epub", url: "Epub", thumbnail: Some("Epub/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Invalid JSON", url: "Invalid JSON", thumbnail: Some("Invalid JSON/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Legacy", url: "Legacy", thumbnail: Some("Legacy/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Metadata", url: "Metadata", thumbnail: Some("Metadata/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Mixed Pages", url: "Mixed Pages", thumbnail: Some("Mixed Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Noxml", url: "Noxml", thumbnail: Some("Noxml/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", url: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", thumbnail: Some("Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Zeta", url: "Zeta", thumbnail: Some("Zeta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Zip Pages", url: "Zip Pages", thumbnail: Some("Zip Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }] },
    SearchCase { name: "latest_explicit", filter: "latest", query: "", has_next_page: false, mangas: &[ExpectedManga { title: "alpha 10", url: "alpha 10", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Rar", url: "Rar", thumbnail: Some("Rar/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Format", url: "Format", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Fixture B", url: "Fixture B", thumbnail: Some("Fixture B/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Fixture A", url: "Fixture A", thumbnail: Some("Fixture A/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Empty Manga", url: "Empty Manga", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Cover Edge", url: "Cover Edge", thumbnail: Some("Cover Edge/cover"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "ALPHA 1", url: "ALPHA 1", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Alpha 2", url: "Alpha 2", thumbnail: Some("Alpha 2/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Archive Meta", url: "Archive Meta", thumbnail: Some("Archive Meta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Cover Update", url: "Cover Update", thumbnail: Some("Cover Update/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Epub", url: "Epub", thumbnail: Some("Epub/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Invalid JSON", url: "Invalid JSON", thumbnail: Some("Invalid JSON/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Legacy", url: "Legacy", thumbnail: Some("Legacy/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Metadata", url: "Metadata", thumbnail: Some("Metadata/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Mixed Pages", url: "Mixed Pages", thumbnail: Some("Mixed Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Noxml", url: "Noxml", thumbnail: Some("Noxml/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", url: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", thumbnail: Some("Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Zeta", url: "Zeta", thumbnail: Some("Zeta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Zip Pages", url: "Zip Pages", thumbnail: Some("Zip Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }] },
    SearchCase { name: "popular_desc", filter: "popular_desc", query: "", has_next_page: false, mangas: &[ExpectedManga { title: "Zip Pages", url: "Zip Pages", thumbnail: Some("Zip Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Zeta", url: "Zeta", thumbnail: Some("Zeta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", url: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", thumbnail: Some("Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Rar", url: "Rar", thumbnail: Some("Rar/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Noxml", url: "Noxml", thumbnail: Some("Noxml/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Mixed Pages", url: "Mixed Pages", thumbnail: Some("Mixed Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Metadata", url: "Metadata", thumbnail: Some("Metadata/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Legacy", url: "Legacy", thumbnail: Some("Legacy/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Invalid JSON", url: "Invalid JSON", thumbnail: Some("Invalid JSON/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Format", url: "Format", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Fixture B", url: "Fixture B", thumbnail: Some("Fixture B/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Fixture A", url: "Fixture A", thumbnail: Some("Fixture A/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Epub", url: "Epub", thumbnail: Some("Epub/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Empty Manga", url: "Empty Manga", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Cover Update", url: "Cover Update", thumbnail: Some("Cover Update/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Cover Edge", url: "Cover Edge", thumbnail: Some("Cover Edge/cover"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Archive Meta", url: "Archive Meta", thumbnail: Some("Archive Meta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Alpha 2", url: "Alpha 2", thumbnail: Some("Alpha 2/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "alpha 10", url: "alpha 10", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "ALPHA 1", url: "ALPHA 1", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }] },
    SearchCase { name: "query_a", filter: "popular_asc", query: "a", has_next_page: false, mangas: &[ExpectedManga { title: "ALPHA 1", url: "ALPHA 1", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "alpha 10", url: "alpha 10", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Alpha 2", url: "Alpha 2", thumbnail: Some("Alpha 2/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Archive Meta", url: "Archive Meta", thumbnail: Some("Archive Meta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Cover Update", url: "Cover Update", thumbnail: Some("Cover Update/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Empty Manga", url: "Empty Manga", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Fixture A", url: "Fixture A", thumbnail: Some("Fixture A/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Format", url: "Format", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Invalid JSON", url: "Invalid JSON", thumbnail: Some("Invalid JSON/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Legacy", url: "Legacy", thumbnail: Some("Legacy/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Metadata", url: "Metadata", thumbnail: Some("Metadata/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Mixed Pages", url: "Mixed Pages", thumbnail: Some("Mixed Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Rar", url: "Rar", thumbnail: Some("Rar/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Zeta", url: "Zeta", thumbnail: Some("Zeta/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }, ExpectedManga { title: "Zip Pages", url: "Zip Pages", thumbnail: Some("Zip Pages/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }] },
    SearchCase { name: "query_omega", filter: "popular_asc", query: "\u{3a9}", has_next_page: false, mangas: &[ExpectedManga { title: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", url: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", thumbnail: Some("Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}/cover.jpg"), author: None, artist: None, description: None, genre: None, status: 0 }] },
    SearchCase { name: "query_empty_name", filter: "popular_asc", query: "  ", has_next_page: false, mangas: &[] },
];

pub struct ExpectedChapter {
    pub url: &'static str,
    pub name: &'static str,
    pub chapter_number_bits: u32,
    pub date_upload: i64,
    pub scanlator: Option<&'static str>,
}

pub struct ChapterCase {
    pub manga_url: &'static str,
    pub chapters: &'static [ExpectedChapter],
}

pub const CHAPTER_CASES: &[ChapterCase] = &[
    ChapterCase { manga_url: "ALPHA 1", chapters: &[
    ] },
    ChapterCase { manga_url: "Alpha 2", chapters: &[
        ExpectedChapter { url: "Alpha 2/Chapter 999999999999999999999999999999.cbz", name: "Chapter 999999999999999999999999999999", chapter_number_bits: 1_900_671_690u32, date_upload: 4_102_444_812_000i64, scanlator: None },
        ExpectedChapter { url: "Alpha 2/Chapter 10.cbz", name: "Chapter 10", chapter_number_bits: 1_092_616_192u32, date_upload: 4_102_444_810_000i64, scanlator: None },
        ExpectedChapter { url: "Alpha 2/Chapter -3.cbz", name: "Chapter -3", chapter_number_bits: 1_077_936_128u32, date_upload: 4_102_444_806_000i64, scanlator: None },
        ExpectedChapter { url: "Alpha 2/Chapter 2.cbz", name: "Chapter 2", chapter_number_bits: 1_073_741_824u32, date_upload: 4_102_444_811_000i64, scanlator: None },
        ExpectedChapter { url: "Alpha 2/Chapter 1 extras.cbz", name: "Chapter 1 extras", chapter_number_bits: 1_073_657_938u32, date_upload: 4_102_444_807_000i64, scanlator: None },
        ExpectedChapter { url: "Alpha 2/Chapter 1.5.cbz", name: "Chapter 1.5", chapter_number_bits: 1_069_547_520u32, date_upload: 4_102_444_809_000i64, scanlator: None },
        ExpectedChapter { url: "Alpha 2/Chapter 1.234567890123456789.cbz", name: "Chapter 1.234567890123456789", chapter_number_bits: 1_067_320_914u32, date_upload: 4_102_444_808_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Archive Meta", chapters: &[
        ExpectedChapter { url: "Archive Meta/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_814_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Cover Edge", chapters: &[
        ExpectedChapter { url: "Cover Edge/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_816_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Cover Update", chapters: &[
        ExpectedChapter { url: "Cover Update/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_820_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Empty Manga", chapters: &[
    ] },
    ChapterCase { manga_url: "Epub", chapters: &[
        ExpectedChapter { url: "Epub/Chapter 2.epub", name: "Episode 8", chapter_number_bits: 1_073_741_824u32, date_upload: 1_612_319_706_000i64, scanlator: Some("") },
        ExpectedChapter { url: "Epub/Chapter 1.epub", name: "Episode 7 \u{3a9}", chapter_number_bits: 1_065_353_216u32, date_upload: 1_577_934_245_000i64, scanlator: Some("Pub \u{1f38c}") },
    ] },
    ChapterCase { manga_url: "Fixture A", chapters: &[
        ExpectedChapter { url: "Fixture A/Chapter 3.cbz", name: "Chapter 3", chapter_number_bits: 1_077_936_128u32, date_upload: 4_102_444_829_000i64, scanlator: None },
        ExpectedChapter { url: "Fixture A/Chapter 2.cbz", name: "Chapter 2", chapter_number_bits: 1_073_741_824u32, date_upload: 4_102_444_828_000i64, scanlator: None },
        ExpectedChapter { url: "Fixture A/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_827_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Fixture B", chapters: &[
        ExpectedChapter { url: "Fixture B/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_832_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Format", chapters: &[
    ] },
    ChapterCase { manga_url: "Invalid JSON", chapters: &[
        ExpectedChapter { url: "Invalid JSON/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_837_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Legacy", chapters: &[
        ExpectedChapter { url: "Legacy/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_840_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Metadata", chapters: &[
        ExpectedChapter { url: "Metadata/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_843_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Mixed Pages", chapters: &[
        ExpectedChapter { url: "Mixed Pages/Chapter 1", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_846_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Noxml", chapters: &[
        ExpectedChapter { url: "Noxml/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_860_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Rar", chapters: &[
        ExpectedChapter { url: "Rar/Chapter 1.cbr", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_862_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", chapters: &[
        ExpectedChapter { url: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_865_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Zeta", chapters: &[
        ExpectedChapter { url: "Zeta/Chapter 1 extras.cbz", name: "Chapter 1 extras", chapter_number_bits: 1_073_657_938u32, date_upload: 4_102_444_867_000i64, scanlator: None },
        ExpectedChapter { url: "Zeta/chapter 1 fixed.cbz", name: "chapter 1 fixed", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_869_000i64, scanlator: None },
        ExpectedChapter { url: "Zeta/Chapter 1.cbz", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_868_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "Zip Pages", chapters: &[
        ExpectedChapter { url: "Zip Pages/Chapter 1.zip", name: "Chapter 1", chapter_number_bits: 1_065_353_216u32, date_upload: 4_102_444_871_000i64, scanlator: None },
    ] },
    ChapterCase { manga_url: "alpha 10", chapters: &[
    ] },
];

pub struct PageCase {
    pub chapter_url: &'static str,
    pub error: Option<&'static str>,
    pub pages: &'static [(usize, &'static str, &'static str)],
}

pub const PAGE_CASES: &[PageCase] = &[
    PageCase { chapter_url: "Mixed Pages/Chapter 1", error: None, pages: &[(0usize, "Mixed Pages/Chapter 1/2.png", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d697865642d32"), (1usize, "Mixed Pages/Chapter 1/10.png", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d697865642d3130"), (2usize, "Mixed Pages/Chapter 1/a2.png", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d697865642d6132"), (3usize, "Mixed Pages/Chapter 1/a10.png", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d697865642d613130"), (4usize, "Mixed Pages/Chapter 1/A.JPG", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d697865642d41"), (5usize, "Mixed Pages/Chapter 1/B.png", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d697865642d62"), (6usize, "Mixed Pages/Chapter 1/noext", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d697865642d6e6f657874"), (7usize, "Mixed Pages/Chapter 1/\u{3a9}.png", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d697865642d6f6d656761")] },
    PageCase { chapter_url: "Zip Pages/Chapter 1.zip", error: None, pages: &[(0usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a69702d32"), (1usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a69702d303130"), (2usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a69702d41"), (3usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a69702d62"), (4usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a69702d6e6f657874"), (5usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a69702d737562")] },
    PageCase { chapter_url: "Epub/Chapter 1.epub", error: None, pages: &[(0usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082657075622d7a")] },
    PageCase { chapter_url: "Epub/Chapter 2.epub", error: None, pages: &[(0usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082657075622d7a")] },
    PageCase { chapter_url: "Fixture A/Chapter 1.cbz", error: None, pages: &[(0usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082666978747572652d612d6331"), (1usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082666978747572652d612d63312d62")] },
    PageCase { chapter_url: "Fixture A/Chapter 2.cbz", error: None, pages: &[(0usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082666978747572652d612d6332"), (1usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082666978747572652d612d63322d62")] },
    PageCase { chapter_url: "Alpha 2/Chapter 10.cbz", error: None, pages: &[(0usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082616c706861322d633130"), (1usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082616c706861322d6331302d62")] },
    PageCase { chapter_url: "Zeta/Chapter 1.cbz", error: None, pages: &[(0usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a6574612d6331"), (1usize, "", "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a6574612d63312d62")] },
    PageCase { chapter_url: "Format/note.txt", error: Some("Invalid chapter format"), pages: &[] },
    PageCase { chapter_url: "Format/missing.cbz", error: Some("Chapter not found"), pages: &[] },
];

pub struct DetailCase {
    pub manga_url: &'static str,
    pub manga: ExpectedManga,
    pub files_after: &'static [&'static str],
}

pub const DETAIL_CASES: &[DetailCase] = &[
    DetailCase { manga_url: "Metadata", manga: ExpectedManga { title: "S\u{e9}ries \u{3a9}", url: "Metadata", thumbnail: None, author: Some("Writer A, Writer B"), artist: Some("Pen A,Pen B, Ink A, Col A, Let A, Cover A"), description: Some("R\u{e9}sum\u{e9} \u{1f38c}"), genre: Some("Action ,  Drama, Tag1 , Tag2, Cat1, Cat2"), status: 2 }, files_after: &["Chapter 1.cbz", "ComicInfo.xml"] },
    DetailCase { manga_url: "Legacy", manga: ExpectedManga { title: "Legacy Title \u{3a9}", url: "Legacy", thumbnail: None, author: Some("A"), artist: Some("B"), description: Some("D"), genre: Some("G1, G2"), status: 2 }, files_after: &["Chapter 1.cbz", "details.json"] },
    DetailCase { manga_url: "Invalid JSON", manga: ExpectedManga { title: "Invalid JSON", url: "Invalid JSON", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, files_after: &["Chapter 1.cbz", "details.json"] },
    DetailCase { manga_url: "Noxml", manga: ExpectedManga { title: "Noxml", url: "Noxml", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, files_after: &[".noxml", "Chapter 1.cbz"] },
    DetailCase { manga_url: "Archive Meta", manga: ExpectedManga { title: "S\u{e9}ries \u{3a9}", url: "Archive Meta", thumbnail: None, author: Some("Writer A, Writer B"), artist: Some("Pen A,Pen B, Ink A, Col A, Let A, Cover A"), description: Some("R\u{e9}sum\u{e9} \u{1f38c}"), genre: Some("Action ,  Drama, Tag1 , Tag2, Cat1, Cat2"), status: 2 }, files_after: &["Chapter 1.cbz", "ComicInfo.xml"] },
    DetailCase { manga_url: "Fixture A", manga: ExpectedManga { title: "Fixture A", url: "Fixture A", thumbnail: Some("Fixture A/cover.png"), author: None, artist: None, description: None, genre: None, status: 0 }, files_after: &[".noxml", "Chapter 1.cbz", "Chapter 2.cbz", "Chapter 3.cbz", "cover.png"] },
    DetailCase { manga_url: "Epub", manga: ExpectedManga { title: "Epub", url: "Epub", thumbnail: None, author: None, artist: None, description: None, genre: None, status: 0 }, files_after: &[".noxml", "Chapter 1.epub", "Chapter 2.epub"] },
];

pub struct SearchFileCase {
    pub manga_url: &'static str,
    pub files: &'static [&'static str],
    pub cover_hex: Option<&'static str>,
}

pub const SEARCH_FILES: &[SearchFileCase] = &[
    SearchFileCase { manga_url: "ALPHA 1", files: &["note.txt"], cover_hex: None },
    SearchFileCase { manga_url: "Alpha 2", files: &["Chapter -3.cbz", "Chapter 1 extras.cbz", "Chapter 1.234567890123456789.cbz", "Chapter 1.5.cbz", "Chapter 10.cbz", "Chapter 2.cbz", "Chapter 999999999999999999999999999999.cbz", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082616c706861322d70726563697365") },
    SearchFileCase { manga_url: "Archive Meta", files: &["Chapter 1.cbz", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082617263686976652d6331") },
    SearchFileCase { manga_url: "Cover Edge", files: &["Chapter 1.cbz", "cover", "cover.txt"], cover_hex: None },
    SearchFileCase { manga_url: "Cover Update", files: &["Chapter 1.cbz", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082636f7665722d757064617465") },
    SearchFileCase { manga_url: "Empty Manga", files: &["note.txt"], cover_hex: None },
    SearchFileCase { manga_url: "Epub", files: &["Chapter 1.epub", "Chapter 2.epub", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082657075622d7a") },
    SearchFileCase { manga_url: "Fixture A", files: &["Chapter 1.cbz", "Chapter 2.cbz", "Chapter 3.cbz", "cover.png"], cover_hex: None },
    SearchFileCase { manga_url: "Fixture B", files: &["Chapter 1.cbz", "cover.png"], cover_hex: None },
    SearchFileCase { manga_url: "Format", files: &["note.txt"], cover_hex: None },
    SearchFileCase { manga_url: "Invalid JSON", files: &["Chapter 1.cbz", "cover.jpg", "details.json"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082696e76616c69642d6331") },
    SearchFileCase { manga_url: "Legacy", files: &["Chapter 1.cbz", "cover.jpg", "details.json"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826c65676163792d6331") },
    SearchFileCase { manga_url: "Metadata", files: &["Chapter 1.cbz", "ComicInfo.xml", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d6574612d6331") },
    SearchFileCase { manga_url: "Mixed Pages", files: &["Chapter 1", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826d697865642d32") },
    SearchFileCase { manga_url: "Noxml", files: &[".noxml", "Chapter 1.cbz", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260826e6f786d6c2d6331") },
    SearchFileCase { manga_url: "Rar", files: &["Chapter 1.cbr", "cover.png"], cover_hex: None },
    SearchFileCase { manga_url: "Unicode \u{3a9} \u{6f2b}\u{753b} \u{1f38c}", files: &["Chapter 1.cbz", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae426082756e69636f64652d6331") },
    SearchFileCase { manga_url: "Zeta", files: &["Chapter 1 extras.cbz", "Chapter 1.cbz", "chapter 1 fixed.cbz", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a6574612d6331") },
    SearchFileCase { manga_url: "Zip Pages", files: &["Chapter 1.zip", "cover.jpg"], cover_hex: Some("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63fcffffff0300050001a5f645400000000049454e44ae4260827a69702d32") },
    SearchFileCase { manga_url: "alpha 10", files: &["note.txt"], cover_hex: None },
];

pub struct FormatCase {
    pub chapter_url: &'static str,
    pub format: Option<&'static str>,
    pub error: Option<&'static str>,
}

pub const FORMAT_CASES: &[FormatCase] = &[
    FormatCase { chapter_url: "Mixed Pages/Chapter 1", format: Some("directory"), error: None },
    FormatCase { chapter_url: "Zip Pages/Chapter 1.zip", format: Some("zip"), error: None },
    FormatCase { chapter_url: "Epub/Chapter 1.epub", format: Some("epub"), error: None },
    FormatCase { chapter_url: "Epub/Chapter 2.epub", format: Some("epub"), error: None },
    FormatCase { chapter_url: "Fixture A/Chapter 1.cbz", format: Some("zip"), error: None },
    FormatCase { chapter_url: "Fixture A/Chapter 2.cbz", format: Some("zip"), error: None },
    FormatCase { chapter_url: "Alpha 2/Chapter 10.cbz", format: Some("zip"), error: None },
    FormatCase { chapter_url: "Zeta/Chapter 1.cbz", format: Some("zip"), error: None },
    FormatCase { chapter_url: "Format/note.txt", format: None, error: Some("Invalid chapter format") },
    FormatCase { chapter_url: "Format/missing.cbz", format: None, error: Some("Chapter not found") },
    FormatCase { chapter_url: "Rar/Chapter 1.cbr", format: Some("rar"), error: None },
    FormatCase { chapter_url: "ALPHA 1/note.txt", format: None, error: Some("Invalid chapter format") },
];
