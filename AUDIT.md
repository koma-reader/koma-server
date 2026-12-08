# Rust idiom audit

The port reads like Kotlin in a few measurable ways. This file is the work list; workers fix from it, the integrator (Claude) merges.
Baseline 2026-12-06, after batch 0 (commit "idiom lint autofix": 103 files, `to_owned`, `Self`, `clone_into`).

## What counts
- **Clippy idiom lints** (not yet in `[lints]`; they move there once every module is clean, so `-D warnings` keeps holding):
  `str_to_string`, `use_self`, `derive_partial_eq_without_eq`, `clone_on_ref_ptr`, `significant_drop_tightening`, `useless_let_if_seq`, `branches_sharing_code`, `or_fun_call`, `significant_drop_in_scrutinee`, `unused_peekable`, `redundant_clone`.
  Run: `cargo clippy --manifest-path core/Cargo.toml -- -W clippy::str_to_string -W clippy::use_self -W clippy::derive_partial_eq_without_eq -W clippy::clone_on_ref_ptr -W clippy::significant_drop_tightening -W clippy::useless_let_if_seq -W clippy::branches_sharing_code -W clippy::or_fun_call -W clippy::significant_drop_in_scrutinee -W clippy::unused_peekable -W clippy::redundant_clone`
- **ast-grep rules** (`sgconfig.yml`, `rules/`): `ast-grep scan core/src app/src source-api/src` from `rust/`.
  `kotlin-getter` (`get_*(&self)`), `kotlin-type-suffix` (`*Manager`, `*Service`, …), `owned-ref-param` (`&String`/`&Vec`/`&Box` params), `static-only-impl` (fieldless structs; async-graphql roots and directives are fine, ignore them).
- **Stringly errors**: `Result<_, String>` where Kotlin threw an exception with a message. Rust way: the module's `Error` enum (house pattern: `core/src/library/mod.rs`, hand-written `Display` + `std::error::Error` + `From`, no new crates).

## Hard limits (every worker)
1. Behavior identical. Every error **message text stays byte-for-byte** (it reaches GraphQL/HTTP responses and recorded cases): move the old `format!` into the variant's `Display` arm.
2. Do not edit tests, fixtures, `app-cases/`, or Kotlin sources. A fix that needs a test change is not yours: skip it and list it in your report.
3. Do not rename anything used outside your modules (`rg` the name across `core/src app/src source-api/src` first). Cross-module renames are a final pass by the integrator.
4. Never rename async-graphql resolver methods or fields (the Rust name is the GraphQL field name) nor anything in `source-api` that crosses the WIT boundary (`guest.rs`, `wit/`).
5. No code comments (rust/AGENTS.md), no `#[allow]`/`#[expect]` to silence a lint, no new dependencies.
6. Allowed: `cargo check`, `cargo clippy`, `cargo fmt`. Not allowed: `cargo build`, `cargo test`, `cargo install`, release builds, running the server.
7. Commit on your branch only; never merge.

## Out of scope (recorded, not for workers)
- `Arc<dyn Tracker>` registry + `async_trait` (36 `Arc<dyn`, 31 `#[async_trait]`): Kotlin interface hierarchy; enum dispatch would be the Rust shape. Structural, later.
- Tracker ids as `pub const MYANIMELIST: i32 = 1` (`track/manager.rs`): an enum would be idiomatic, but the ints are DB and GraphQL values. Later, with the cross-module pass.
- Public `*Manager`/`*Service` types and public `get_*` methods: integrator's final pass.
- `.clone()` count (≈770 in production code): clippy finds no redundant clones; most feed async-graphql owned outputs. Only fix clones listed below.

## Assignment
| Worker | Thread | Modules (core/src unless noted) | Branch |
| --- | --- | --- | --- |
| W1 | antigravity · gemini-4-neon medium | local, storage | `refactor/w1` |
| W2 | antigravity_2 · gemini-4-neon medium | graphql | `refactor/w2` |
| W3 | codex #1 · gpt-6.2-sol medium | track, download, webui, source, update, extension | `refactor/w3` |
| W4 | codex #2 · gpt-6.2-sol medium | backup, chapter, config, db, h2migrate, library, server, util, shared_prefs, koreader, manga, opds, user, pages, app, source-api, bootstrap, syncyomi, i18n | `refactor/w4` |

## W1 — local, storage

Status: done

### Clippy idiom lints (1)
- [x] `core/src/storage/metadata/epub.rs:102` unused_peekable: `peek` never called on `Peekable` iterator

### Stringly errors → module `Error` enum (49)
- [x] `core/src/storage/metadata/epub.rs:22` pub fn fill_manga_metadata(&mut self) -> Result<MangaEpubMetadata, String> {
- [x] `core/src/storage/metadata/epub.rs:32` pub fn fill_chapter_metadata(&mut self) -> Result<ChapterEpubMetadata, String> {
- [x] `core/src/storage/epub.rs:14` pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
- [x] `core/src/storage/epub.rs:42` pub fn read_entry(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
- [x] `core/src/storage/epub.rs:56` pub fn get_package_href(&mut self) -> Result<String, String> {
- [x] `core/src/storage/epub.rs:71` pub fn get_package_document(&mut self, reference: &str) -> Result<String, String> {
- [x] `core/src/storage/epub.rs:105` pub fn get_images_from_pages(&mut self) -> Result<Vec<String>, String> {
- [ ] `core/src/storage/image_response.rs:111` ) -> Result<(Vec<u8>, String), String> { — skipped: called with `.map_err(Error::Storage)` in `pages/thumbnail_file.rs` and `pages/cache.rs` (outside W1 modules)
- [ ] `core/src/storage/image_response.rs:124` ) -> Result<(String, String), String> { — skipped: called with `.map_err(Error::Storage)` in `pages/thumbnail_file.rs` and `.map_err(Error::Io)` in `download/provider.rs` (outside W1 modules)
- [x] `core/src/storage/image_response.rs:186` ) -> Result<(Vec<u8>, String), String> {
- [x] `core/src/storage/image_response.rs:196` ) -> Result<(Vec<u8>, String), String>
- [x] `core/src/storage/image_response.rs:198` F: FnOnce() -> Result<FetchedImage, String>,
- [x] `core/src/storage/image_response.rs:215` ) -> Result<(Vec<u8>, String), String>
- [x] `core/src/storage/image_response.rs:217` F: FnOnce() -> Result<FetchedImage, String>,
- [ ] `core/src/storage/image_response.rs:253` ) -> Result<(Vec<u8>, String), String> — skipped: called with `.map_err(Error::Storage)` in `pages/cache.rs` (outside W1) and `assert_eq!(error, "...")` in `storage/tests.rs` (tests cannot be edited)
- [ ] `core/src/storage/image_response.rs:255` F: FnOnce() -> Result<FetchedImage, String>, — skipped: closure returns `Result<FetchedImage, String>` in `pages/cache.rs` (outside W1) and `storage/tests.rs` (tests cannot be edited)
- [x] `core/src/storage/metadata/comic_info.rs:85` fn assign(comic_info: &mut ComicInfo, field: Field, text: String) -> Result<(), String> {
- [x] `core/src/storage/metadata/comic_info.rs:123` pub fn parse_comic_info(bytes: &[u8]) -> Result<ComicInfo, String> {
- [x] `core/src/local/cover.rs:27` pub fn find(&self, manga_url: &str) -> Result<Option<PathBuf>, String> {
- [x] `core/src/local/cover.rs:42` pub fn update(&self, manga: &mut Manga, bytes: &[u8]) -> Result<Option<PathBuf>, String> {
- [x] `core/src/local/loader.rs:10` fn read_head(path: &Path) -> Result<Vec<u8>, String> {
- [x] `core/src/local/loader.rs:21` head: impl FnOnce() -> Result<Vec<u8>, String>,
- [x] `core/src/local/loader.rs:22` ) -> Result<bool, String> {
- [x] `core/src/local/loader.rs:30` pub fn path_is_image(path: &Path) -> Result<bool, String> {
- [x] `core/src/local/loader.rs:34` pub fn directory_images(directory: &Path) -> Result<Vec<PathBuf>, String> {
- [ ] `core/src/local/loader.rs:51` pub fn zip_images(path: &Path) -> Result<Vec<(usize, String)>, String> { — skipped: called with `.map_err(Error::Storage)` in `pages/page.rs` (outside W1 modules)
- [ ] `core/src/local/loader.rs:78` pub fn zip_entry_bytes(path: &Path, entry_name: &str) -> Result<Option<Vec<u8>>, String> { — skipped: called with `.map_err(Error::Storage)` in `pages/page.rs` (outside W1 modules)
- [x] `core/src/local/loader.rs:93` pub fn epub_images(path: &Path) -> Result<Vec<String>, String> {
- [x] `core/src/local/loader.rs:98` pub fn rar_images(path: &Path) -> Result<Vec<String>, String> {
- [x] `core/src/local/loader.rs:103` pub fn rar_entry_bytes(path: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
- [x] `core/src/local/source.rs:111` pub fn get_popular_manga(&self, page: usize) -> Result<MangasPage, String> {
- [x] `core/src/local/source.rs:115` pub fn get_latest_updates(&self, page: usize) -> Result<MangasPage, String> {
- [x] `core/src/local/source.rs:124` ) -> Result<MangasPage, String> {
- [x] `core/src/local/source.rs:176` fn to_manga(&self, dir: &Path) -> Result<Manga, String> {
- [x] `core/src/local/source.rs:187` fn load_manga_metadata(&self, manga: &mut Manga) -> Result<(), String> {
- [x] `core/src/local/source.rs:199` pub fn get_chapter_list(&self, manga: &Manga) -> Result<Vec<Chapter>, String> {
- [x] `core/src/local/source.rs:225` fn to_chapter(manga: &Manga, path: &Path, name: &str) -> Result<Chapter, String> {
- [x] `core/src/local/source.rs:266` fn cover_bytes(format: &Format) -> Result<Option<Vec<u8>>, String> {
- [ ] `core/src/local/source.rs:294` pub fn get_page_list(&self, chapter: &Chapter) -> Result<Vec<Page>, String> { — skipped: `local/tests.rs:227` calls `error.as_str()` (tests cannot be edited)
- [ ] `core/src/local/source.rs:349` pub fn get_format(&self, chapter: &Chapter) -> Result<Format, String> { — skipped: `local/tests.rs:306` calls `error.as_str()` (tests cannot be edited)
- [x] `core/src/local/source.rs:368` ) -> Result<(Manga, Vec<Chapter>), String> {
- [x] `core/src/local/source.rs:381` pub fn get_manga_details(&self, manga: &mut Manga) -> Result<(), String> {
- [x] `core/src/local/source.rs:389` fn apply_metadata(&self, manga: &mut Manga) -> Result<(), String> {
- [x] `core/src/local/source.rs:417` ) -> Result<(), String> {
- [x] `core/src/local/source.rs:435` ) -> Result<Option<PathBuf>, String> {
- [x] `core/src/local/source.rs:450` fn copy_comic_info_file(bytes: &[u8], folder: Option<&Path>) -> Result<PathBuf, String> {
- [x] `core/src/local/source.rs:457` fn apply_comic_info_file(file: &Path, manga: &mut Manga) -> Result<(), String> {
- [x] `core/src/local/source.rs:510` fn read_zip_index(path: &Path, index: usize) -> Result<Vec<u8>, String> {
- [x] `core/src/local/model.rs:22` pub fn read(&self) -> Result<Vec<u8>, String> {

### Kotlin getters (17): drop `get_` only if every caller is inside your modules; else leave for the final pass
- [ ] `core/src/storage/epub.rs:56` pub: `pub fn get_package_href(&mut self) -> Result<String, String> {` — skipped: called in `storage/tests.rs:85` (tests cannot be edited)
- [x] `core/src/storage/epub.rs:71` pub: `pub fn get_package_document(&mut self, reference: &str) -> Result<String, String> {`
- [x] `core/src/storage/epub.rs:80` pub: `pub fn get_pages_from_document(&self, document: &str) -> Vec<String> {`
- [ ] `core/src/storage/epub.rs:105` pub: `pub fn get_images_from_pages(&mut self) -> Result<Vec<String>, String> {` — skipped: called in `storage/tests.rs:91` (tests cannot be edited)
- [x] `core/src/local/file_system.rs:19` pub: `pub fn get_base_directories(&self) -> &[PathBuf] {`
- [x] `core/src/local/file_system.rs:24` pub: `pub fn get_files_in_base_directories(&self) -> Vec<PathBuf> {`
- [x] `core/src/local/file_system.rs:38` pub: `pub fn get_manga_directory(&self, name: &str) -> Option<PathBuf> {`
- [x] `core/src/local/file_system.rs:45` pub: `pub fn get_files_in_manga_directory(&self, name: &str) -> Vec<PathBuf> {`
- [x] `core/src/local/source.rs:107` pub: `pub fn get_filter_list(&self) -> FilterList {`
- [x] `core/src/local/source.rs:111` pub: `pub fn get_popular_manga(&self, page: usize) -> Result<MangasPage, String> {`
- [ ] `core/src/local/source.rs:115` pub: `pub fn get_latest_updates(&self, page: usize) -> Result<MangasPage, String> {` — skipped: called in `local/tests.rs:159` (tests cannot be edited)
- [ ] `core/src/local/source.rs:119` pub: `pub fn get_search_manga(` — skipped: called in `local/tests.rs:161, 276` (tests cannot be edited)
- [ ] `core/src/local/source.rs:199` pub: `pub fn get_chapter_list(&self, manga: &Manga) -> Result<Vec<Chapter>, String> {` — skipped: called in `local/tests.rs:191` (tests cannot be edited)
- [ ] `core/src/local/source.rs:294` pub: `pub fn get_page_list(&self, chapter: &Chapter) -> Result<Vec<Page>, String> {` — skipped: called in `local/tests.rs:216` (tests cannot be edited)
- [ ] `core/src/local/source.rs:349` pub: `pub fn get_format(&self, chapter: &Chapter) -> Result<Format, String> {` — skipped: called in `local/tests.rs:294` (tests cannot be edited)
- [ ] `core/src/local/source.rs:362` pub: `pub fn get_manga_update(` — skipped: called in `local/tests.rs:253` (tests cannot be edited)
- [x] `core/src/local/source.rs:381` pub: `pub fn get_manga_details(&self, manga: &mut Manga) -> Result<(), String> {`

## W2 — graphql

Status: done

### Clippy idiom lints (38)
- [ ] `core/src/graphql/api_category/mod.rs:35` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_category/mod.rs:38` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_jobs/mod.rs:24` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_jobs/mod.rs:27` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_jobs/mod.rs:35` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_source/mod.rs:112` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_source/mod.rs:119` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_track/mod.rs:20` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_track/mod.rs:27` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_track/mod.rs:34` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [x] `core/src/graphql/api_user/user_query.rs:462` useless_let_if_seq: `if _ { .. } else { .. }` is an expression
- [ ] `core/src/graphql/api_user/mod.rs:16` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_user/mod.rs:24` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/api_user/mod.rs:33` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [x] `core/src/graphql/context.rs:27` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/http.rs:107` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/http.rs:259` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/http.rs:333` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [ ] `core/src/graphql/schema.rs:22` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/schema.rs:33` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [ ] `core/src/graphql/schema.rs:44` useless_let_if_seq: `if _ { .. } else { .. }` is an expression — skipped: emitted by async_graphql derive macro; #[allow]/#[expect] forbidden by hard limit 5
- [x] `core/src/graphql/types/category_type.rs:102` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/extension_store_type.rs:51` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/manga_type.rs:178` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/manga_type.rs:189` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/manga_type.rs:200` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/manga_type.rs:253` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/manga_type.rs:292` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/manga_type.rs:320` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/manga_user_type.rs:35` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/manga_user_type.rs:45` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/manga_user_type.rs:55` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/source_type.rs:108` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/track_type.rs:65` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/update_type.rs:76` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/types/update_type.rs:98` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/ws.rs:201` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/graphql/ws.rs:326` significant_drop_tightening: temporary with significant `Drop` can be early dropped

### Stringly errors → module `Error` enum (37)
- [x] `core/src/graphql/types/user_type.rs:22` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/extension_type.rs:61` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/extension_type.rs:65` pub fn from_row_at(row: &Row, offset: usize) -> Result<Self, String> {
- [x] `core/src/graphql/duration.rs:42` pub fn parse(value: &str) -> Result<Self, String> {
- [x] `core/src/graphql/types/extension_store_type.rs:33` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/track_type.rs:121` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/track_type.rs:197` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/chapter_user_type.rs:19` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/chapter_type.rs:54` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/chapter_type.rs:58` pub fn from_row_at(row: &Row, offset: usize) -> Result<Self, String> {
- [x] `core/src/graphql/types/source_type.rs:52` pub fn from_row(row: &Row, source: Option<&dyn Source>) -> Result<Self, String> {
- [x] `core/src/graphql/types/source_type.rs:60` ) -> Result<Self, String> {
- [x] `core/src/graphql/types/category_type.rs:64` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/category_type.rs:68` pub fn from_row_at(row: &Row, offset: usize) -> Result<Self, String> {
- [x] `core/src/graphql/types/row_helpers.rs:40` pub(crate) fn row_i64(row: &Row, idx: usize) -> Result<i64, String> {
- [x] `core/src/graphql/types/row_helpers.rs:44` pub(crate) fn row_opt_i64(row: &Row, idx: usize) -> Result<Option<i64>, String> {
- [x] `core/src/graphql/types/row_helpers.rs:54` pub(crate) fn row_i32(row: &Row, idx: usize) -> Result<i32, String> {
- [x] `core/src/graphql/types/row_helpers.rs:58` pub(crate) fn row_opt_i32(row: &Row, idx: usize) -> Result<Option<i32>, String> {
- [x] `core/src/graphql/types/row_helpers.rs:64` pub(crate) fn row_bool(row: &Row, idx: usize) -> Result<bool, String> {
- [x] `core/src/graphql/types/row_helpers.rs:68` pub(crate) fn row_opt_bool(row: &Row, idx: usize) -> Result<Option<bool>, String> {
- [x] `core/src/graphql/types/row_helpers.rs:72` pub(crate) fn row_f64(row: &Row, idx: usize) -> Result<f64, String> {
- [x] `core/src/graphql/types/row_helpers.rs:84` pub(crate) fn row_f32(row: &Row, idx: usize) -> Result<f32, String> {
- [x] `core/src/graphql/types/row_helpers.rs:89` pub(crate) fn row_string(row: &Row, idx: usize) -> Result<String, String> {
- [x] `core/src/graphql/types/row_helpers.rs:93` pub(crate) fn row_opt_string(row: &Row, idx: usize) -> Result<Option<String>, String> {
- [x] `core/src/graphql/types/meta_type.rs:51` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/meta_type.rs:81` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/meta_type.rs:111` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/meta_type.rs:141` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/meta_type.rs:169` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/manga_user_type.rs:23` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/manga_type.rs:123` pub fn from_row(row: &Row) -> Result<Self, String> {
- [x] `core/src/graphql/types/manga_type.rs:127` pub fn from_row_at(row: &Row, offset: usize) -> Result<Self, String> {
- [x] `core/src/graphql/api_source/extension_query.rs:273` fn extension_pkg_name_key(row: &Row) -> std::result::Result<String, String> {
- [x] `core/src/graphql/api_source/extension_store_query.rs:156` fn extension_store_index_url_key(row: &Row) -> std::result::Result<String, String> {
- [x] `core/src/graphql/api_source/mod.rs:45` map: impl Fn(&Row) -> std::result::Result<T, String>,
- [x] `core/src/graphql/api_source/mod.rs:67` key: fn(&Row) -> std::result::Result<K, String>,
- [x] `core/src/graphql/api_source/source_query.rs:201` fn source_id_key(row: &Row) -> std::result::Result<i64, String> {

### Kotlin getters (0): drop `get_` only if every caller is inside your modules; else leave for the final pass
- none

## W3 — track, download, webui, source, update, extension

Status: complete

### Clippy idiom lints (16)
- [x] `core/src/download/downloader.rs:153` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/download/manager.rs:414` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/download/manager.rs:553` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/source/client.rs:290` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/source/wasm.rs:204` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/source/wasm_extensions.rs:46` or_fun_call: function call inside of `unwrap_or`
- [x] `core/src/track/manager.rs:49` clone_on_ref_ptr: using `.clone()` on a ref-counted pointer
- [x] `core/src/track/manager.rs:50` clone_on_ref_ptr: using `.clone()` on a ref-counted pointer
- [x] `core/src/track/manager.rs:51` clone_on_ref_ptr: using `.clone()` on a ref-counted pointer
- [x] `core/src/track/manager.rs:52` clone_on_ref_ptr: using `.clone()` on a ref-counted pointer
- [x] `core/src/track/manager.rs:53` clone_on_ref_ptr: using `.clone()` on a ref-counted pointer
- [x] `core/src/track/manager.rs:55` clone_on_ref_ptr: using `.clone()` on a ref-counted pointer
- [x] `core/src/track/mangabaka.rs:698` clone_on_ref_ptr: using `.clone()` on a ref-counted pointer
- [x] `core/src/update/model.rs:21` derive_partial_eq_without_eq: you are deriving `PartialEq` and can implement `Eq`
- [x] `core/src/update/model.rs:61` derive_partial_eq_without_eq: you are deriving `PartialEq` and can implement `Eq`
- [x] `core/src/webui/manager.rs:171` significant_drop_tightening: temporary with significant `Drop` can be early dropped

### Stringly errors → module `Error` enum (4)
- [ ] `core/src/source/wasm.rs:46` async fn send(&mut self, request: wit_http::Request) -> Result<wit_http::Response, String> { — skipped: the generated WIT HTTP host trait requires a string error.
- [ ] `core/src/source/wasm.rs:261` result: wasmtime::Result<Result<exports::suwayomi::extension::source::Fetched, String>>, — skipped: the raw generated WIT export returns a string error, which this adapter already decodes to SourceError.
- [x] `core/src/source/host_http.rs:354` ) -> Result<FlareSolverResponse, String> {
- [x] `core/src/source/host_http.rs:425` ) -> Result<String, String> {

### Kotlin getters (37): drop `get_` only if every caller is inside your modules; else leave for the final pass
- [ ] `core/src/update/updater.rs:203` pub: `pub fn get_last_update_timestamp(&self) -> i64 {` — skipped: called by GraphQL and update tests.
- [ ] `core/src/update/updater.rs:212` pub: `pub fn get_last_automated_update_timestamp(&self) -> i64 {` — skipped: called by update tests.
- [ ] `core/src/update/updater.rs:241` pub: `pub fn get_status(&self) -> UpdateUpdates {` — skipped: called by GraphQL and update tests.
- [ ] `core/src/update/updater.rs:246` pub: `pub fn get_status_deprecated(&self) -> UpdateStatus {` — skipped: called by GraphQL and update tests.
- [x] `core/src/update/model.rs:159` private: `fn get_last_update(&self) -> i64 {`
- [x] `core/src/update/model.rs:167` private: `fn get_last_automated_update(&self) -> i64 {`
- [x] `core/src/download/manager.rs:71` private: `fn get_or_create_downloader(&self, source_id: i64) -> Arc<Downloader> {`
- [ ] `core/src/download/manager.rs:222` pub: `pub fn get_status(&self) -> DownloadStatus {` — skipped: called by GraphQL and download tests.
- [ ] `core/src/download/manager.rs:227` pub: `pub fn get_download_updates(&self, add_initial: bool) -> DownloadUpdates {` — skipped: called by GraphQL and download tests.
- [ ] `core/src/download/manager.rs:268` pub: `pub async fn get_old_status(&self, status: &DownloadStatus) -> Result<OldDownloadStatus> {` — skipped: called by download tests.
- [ ] `core/src/track/mod.rs:159` private: `fn get_if_auth_expired(&self, user_id: i32) -> bool {` — skipped: called by the GraphQL tracker data loader.
- [ ] `core/src/track/manager.rs:77` pub: `pub fn get_tracker(&self, id: i32) -> Option<Arc<dyn Tracker>> {` — skipped: called by GraphQL, backup, and tracker tests.
- [ ] `core/src/track/manager.rs:85` pub: `pub fn get_deletable(&self, id: i32) -> Option<Arc<dyn DeletableTracker>> {` — skipped: called by GraphQL and tracker tests.
- [x] `core/src/track/kitsu.rs:302` pub: `pub async fn get_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<Track> {`
- [x] `core/src/track/kitsu.rs:320` pub: `pub async fn get_current_user(&self, user_id: i32) -> TrackResult<String> {`
- [x] `core/src/track/shikimori.rs:389` pub: `pub async fn get_current_user(&self, user_id: i32) -> TrackResult<i32> {`
- [x] `core/src/track/mangaupdates.rs:347` private: `async fn get_series_rating(&self, user_id: i32, remote_id: i64) -> Option<MURating> {`
- [x] `core/src/track/mangaupdates.rs:355` private: `async fn get_series_list_item(`
- [ ] `core/src/track/preferences.rs:40` private: `fn get_string(&self, key: &str) -> Option<String> {` — skipped: implements KeyValueStore::get_string, which is called by shared_prefs tests.
- [ ] `core/src/track/preferences.rs:62` private: `fn get_bool(&self, key: &str) -> Option<bool> {` — skipped: implements KeyValueStore::get_bool, which is called by shared_prefs tests.
- [ ] `core/src/track/preferences.rs:99` private: `fn get_string(&self, key: &str) -> Option<String> {` — skipped: implements KeyValueStore::get_string, which is called by shared_prefs tests.
- [ ] `core/src/track/preferences.rs:111` private: `fn get_bool(&self, key: &str) -> Option<bool> {` — skipped: implements KeyValueStore::get_bool, which is called by shared_prefs tests.
- [x] `core/src/track/preferences.rs:140` pub: `pub fn get_track_username(&self, user_id: i32, tracker_id: i32) -> String {`
- [x] `core/src/track/preferences.rs:147` pub: `pub fn get_track_password(&self, user_id: i32, tracker_id: i32) -> String {`
- [x] `core/src/track/preferences.rs:180` pub: `pub fn get_track_token(&self, user_id: i32, tracker_id: i32) -> String {`
- [x] `core/src/track/preferences.rs:202` pub: `pub fn get_score_type(&self, user_id: i32, tracker_id: i32) -> String {`
- [x] `core/src/webui/client.rs:137` private: `async fn get_text(&self, url: &str) -> Result<String, Error> {`
- [x] `core/src/track/myanimelist.rs:333` pub: `pub async fn get_access_token(`
- [x] `core/src/track/myanimelist.rs:343` pub: `pub async fn get_current_user(&self, user_id: i32) -> TrackResult<String> {`
- [x] `core/src/track/myanimelist.rs:360` pub: `pub async fn get_manga_details(&self, user_id: i32, id: i64) -> TrackResult<TrackSearch> {`
- [x] `core/src/track/mangabaka.rs:102` pub: `pub fn get_status(&self) -> TrackResult<i32> {`
- [x] `core/src/track/mangabaka.rs:762` pub: `pub async fn get_access_token(`
- [x] `core/src/track/mangabaka.rs:773` pub: `pub async fn get_current_user(&self, user_id: i32) -> TrackResult<MangaBakaUserProfile> {`
- [x] `core/src/track/mangabaka.rs:785` pub: `pub async fn get_manga_details(`
- [x] `core/src/track/bangumi.rs:395` pub: `pub async fn get_username(&self, user_id: i32) -> TrackResult<String> {`
- [x] `core/src/track/anilist.rs:525` pub: `pub async fn get_lib_manga(`
- [x] `core/src/track/anilist.rs:546` pub: `pub async fn get_current_user(&self, user_id: i32) -> TrackResult<(i32, String)> {`

## W4 — backup, chapter, config, db, h2migrate, library, server, util, shared_prefs, koreader, manga, opds, user, pages, app, source-api, bootstrap, syncyomi, i18n

Status: addressed, with five getter renames deferred

The all-targets Clippy baseline also reports diagnostics in test code. Those are outside the audit edits under hard limit 2.

### Clippy idiom lints (16)
- [x] `source-api/src/types.rs:89` derive_partial_eq_without_eq: you are deriving `PartialEq` and can implement `Eq`
- [x] `core/src/backup/models.rs:200` derive_partial_eq_without_eq: you are deriving `PartialEq` and can implement `Eq`
- [x] `core/src/backup/models.rs:226` derive_partial_eq_without_eq: you are deriving `PartialEq` and can implement `Eq`
- [x] `core/src/chapter/download_helper.rs:135` branches_sharing_code: all match arms end with the same expression
- [x] `core/src/chapter/download_ready.rs:21` clone_on_ref_ptr: using `.clone()` on a ref-counted pointer
- [x] `core/src/chapter/download_ready.rs:68` useless_let_if_seq: `if _ { .. } else { .. }` is an expression
- [x] `core/src/chapter/download_ready.rs:224` branches_sharing_code: all if blocks contain the same code at the end
- [x] `core/src/config/editor.rs:60` branches_sharing_code: all if blocks contain the same code at the start
- [x] `core/src/config/mod.rs:143` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/config/mod.rs:159` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/db/mod.rs:15` significant_drop_in_scrutinee: temporary with significant `Drop` in `match` scrutinee will live until the end of the `match` expression
- [x] `core/src/h2migrate/mod.rs:94` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/library/thumbnail.rs:72` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/server/jetty.rs:16` or_fun_call: function call inside of `map_or`
- [x] `core/src/server/session.rs:38` significant_drop_tightening: temporary with significant `Drop` can be early dropped
- [x] `core/src/util/chapter.rs:138` useless_let_if_seq: `if _ { .. } else { .. }` is an expression

### Stringly errors → module `Error` enum (25)
- [x] `app/src/main.rs:8` async fn main() -> Result<(), String> {
- [x] `app/src/main.rs:19` async fn serve(app: Router, port: u16) -> Result<(), String> {
- [x] `core/src/chapter/ops.rs:920` ) -> Result<HashMap<i32, HashMap<String, String>>> { — already returns chapter::Error
- [x] `core/src/chapter/ops.rs:949` ) -> Result<HashMap<String, String>> { — already returns chapter::Error
- [x] `core/src/backup/handlers/source.rs:12` ) -> Result<HashMap<i64, BTreeMap<String, String>>> { — already returns backup::Error
- [x] `core/src/util/lang.rs:44` pub fn chop(string: &str, count: i32) -> Result<String, String> {
- [x] `core/src/util/lang.rs:48` pub fn chop_with(string: &str, count: i32, replacement: &str) -> Result<String, String> {
- [x] `core/src/util/lang.rs:63` pub fn truncate_center(string: &str, count: i32) -> Result<String, String> {
- [x] `core/src/util/lang.rs:67` pub fn truncate_center_with(string: &str, count: i32, replacement: &str) -> Result<String, String> {
- [x] `core/src/util/lang.rs:88` pub fn take_bytes(string: &str, count: i32) -> Result<String, String> {
- [x] `core/src/backup/handlers/manga.rs:59` ) -> Result<BTreeMap<String, String>> { — already returns backup::Error
- [x] `core/src/backup/handlers/manga.rs:94` ) -> Result<BTreeMap<String, String>> { — already returns backup::Error
- [x] `core/src/shared_prefs.rs:90` fn parse(xml: &str) -> io::Result<BTreeMap<String, String>> {
- [x] `core/src/config/upgrade.rs:83` pub fn upgrade(user_text: &str) -> Result<Option<String>, String> {
- [x] `core/src/config/mod.rs:47` pub fn file_values(root: &Path) -> Result<BTreeMap<String, Value>, String> {
- [x] `core/src/config/mod.rs:66` fn merged(user_text: &str) -> Result<HoconValue, String> {
- [x] `core/src/config/mod.rs:106` pub fn open(root: &Path, props: HashMap<String, String>) -> Result<Self, String> {
- [x] `core/src/config/mod.rs:140` pub fn set(&self, key: &str, value: &Value) -> Result<(), String> {
- [x] `core/src/config/mod.rs:158` pub fn reset(&self) -> Result<(), String> {
- [x] `core/src/koreader/store.rs:142` ) -> Result<HashMap<String, String>, Error> { — already returns the store Error enum
- [x] `core/src/manga/source_ops.rs:139` ) -> Result<HashMap<i64, HashMap<String, String>>> { — already returns manga::Error
- [x] `core/src/opds/i18n.rs:82` fn parse_strings(xml: &str) -> Result<HashMap<String, String>, I18nError> { — already returns I18nError
- [x] `core/src/manga/manga_ops.rs:277` ) -> Result<HashMap<String, String>> { — already returns manga::Error
- [x] `core/src/user/meta.rs:32` pub async fn get_meta_map(conn: &Connection, user_id: i64) -> Result<BTreeMap<String, String>> { — already returns user::Error
- [x] `core/src/library/category.rs:444` ) -> Result<indexmap::IndexMap<String, String>> { — already returns library::Error
- [x] `core/src/library/category.rs:462` ) -> Result<indexmap::IndexMap<i32, indexmap::IndexMap<String, String>>> { — already returns library::Error

### Kotlin getters (5): drop `get_` only if every caller is inside your modules; else leave for the final pass
- [ ] `core/src/pages/chapter_files.rs:51` pub: `pub fn get_image(&self, index: i32) -> Result<(Vec<u8>, String), Error> {` — skipped: renaming get_image would require changing pages tests
- [ ] `core/src/config/mod.rs:136` pub: `pub fn get_json(&self, key: &str) -> Option<Value> {` — skipped: get_json has callers in GraphQL, REST, source, and webui, and in tests
- [ ] `core/src/koreader/service.rs:51` pub: `pub async fn get_status(&self, user_id: i64) -> Result<KoSyncStatus, Error> {` — skipped: get_status has a GraphQL caller and a test caller
- [ ] `core/src/backup/import.rs:72` pub: `pub fn get_restore_state(&self, id: &str) -> Option<BackupRestoreState> {` — skipped: get_restore_state has GraphQL callers and test callers
- [ ] `core/src/manga/search.rs:38` pub: `pub async fn get_filter_list(` — skipped: renaming get_filter_list would require changing manga tests

### Clone-all conversion
- [x] `core/src/chapter/ops.rs:71` `MangaRow::to_s_manga(&self)` clones 8 fields; if no caller uses the row afterwards, make it `into_s_manga(self)`.

## Final pass (integrator) — done 2026-12-06
- Batch 1 (W1–W4) merged with no integration fixes; 687 core tests pass.
- Types renamed: TrackerManager→Trackers, DownloadManager→DownloadQueue, LocalCoverManager→LocalCovers, WebInterfaceManager→WebInterface, WebUiManager→WebUiControl, SyncService→SyncStates (module file names kept).
- Getters renamed: Updater `last_update_timestamp`, `last_automated_update_timestamp`, `status`, `status_deprecated`; DownloadQueue `status`.
- Kept on purpose: keyed lookups (`get_tracker(id)`, `get_json(key)`, `get_string(key)`, `get_restore_state(id)`, `get_image(index)`: `get` + key is the Rust convention), local source fetchers that mirror the Source API, the GraphQL resolver `get_web_ui_update_status`.
- Stringly errors kept: WIT boundary (`source/wasm.rs`), and `storage/image_response.rs`, `local/loader.rs`, `local/source.rs` whose tests assert on the `String`.
- `useless_let_if_seq` dropped from the set (fires inside async-graphql derives). Tests got the mechanical `to_string`→`to_owned` autofix.
- Idiom lints are now in every crate's `[lints.clippy]` as `warn`, enforced by `-D warnings`, except `significant_drop_tightening` (132 false hits in tests; production was cleaned in batch 1, re-check it with the audit command). Tests got `Arc::clone(&x)` for `clone_on_ref_ptr`.
- Still open (structural, not started): `Arc<dyn Tracker>` + `async_trait` → enum dispatch; tracker ids `i32` consts → enum.
