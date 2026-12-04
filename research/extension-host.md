# Extension host sidecar: call sites, RPC surface, Rust `Source` trait

Scope: ADR-001 (the JVM keeps running extensions) and ADR-011 (JSON-RPC over the child's stdin/stdout, one Rust `Source` trait).
Paths are relative to `server/src/main/kotlin/` unless they start with `AndroidCompat/`. Line numbers are from branch `rust-port` at 4081b05f.

## 1. How sources are loaded today

- **Loading:** `GetSource.getSource(id)` looks up `SourceTable` -> `ExtensionTable(apkName, classFQName)`, finds `<extensionsRoot>/<apk minus .apk>.jar`, calls `PackageTools.loadExtensionSources(jar, className)` and caches every `Source` the class returns (a `Source` or a `SourceFactory.createSources()`) in `sourceCache: ConcurrentHashMap<Long, Source>` (suwayomi/tachidesk/manga/impl/util/source/GetSource.kt:30-63).
- `getSourceOrNull` logs and swallows every exception. `getSourceOrStub` falls back to `StubSource(id)` (GetSource.kt:66-74).
- **Classloaders:** `PackageTools.jarLoaderMap: ConcurrentHashMap<String, URLClassLoader>`, with a `ChildFirstURLClassLoader` per jar and a mutex per jar. The instance comes from `getDeclaredConstructor().newInstance()` (manga/impl/util/PackageTools.kt:162-216).
- **Install:** APK checks, `dex2jar` (PackageTools.kt:60), `prepareJarAndIcons`, then `setupJar` instantiates the sources to read `id`, `name` and `lang` and writes `ExtensionTable` and `SourceTable` (manga/impl/extension/Extension.kt:369-594). The extension's `lang` is `""`, the single lang, or `"all"` (Extension.kt:525-531).
- **Uninstall/unload:** `GetSource.unregisterSource` for each source, then `jarLoaderMap.remove(jar)?.close()` (Extension.kt:322-333 and 737-761).
- **Cache resets:** changing a preference evicts the source (manga/impl/Source.kt:155). A User-Agent change (from the Cloudflare solver) evicts all sources except id 0 (eu/kanade/tachiyomi/network/NetworkHelper.kt:60-66, GetSource.kt:85-89).

## 2. Every call from server code into extension code

"Over RPC" says whether the call can cross a JSON-RPC boundary as plain data.

| # | Call (caller file:line) | Inputs -> outputs | Over RPC |
|---|---|---|---|
| 1 | `source.id/name/lang/supportsLatest` (manga/impl/Source.kt:46-59, graphql/types/SourceType.kt:59-71, Extension.kt:525-588) | none -> i64, str, str, bool | yes |
| 2 | `source is ConfigurableSource` (Source.kt:55, SourceType.kt:66) | none -> bool | yes |
| 3 | `source.toString()` as `displayName` (Source.kt:57, SourceType.kt:68). Defaults to `"$name (${LANG})"` and can be overridden (source/online/HttpSource.kt:118) | none -> str | yes |
| 4 | `(source as? HttpSource)?.baseUrl` and `getHomeUrl()`, both in `runCatching` (Source.kt:59, SourceType.kt:69-70) | none -> str or null | yes |
| 5 | `getPopularManga(page)` and `getLatestUpdates(page)` (graphql/mutations/SourceMutation.kt:327-332, manga/impl/MangaList.kt:42-45, opds/repository/MangaRepository.kt:301-303) | i32 -> `MangasPage{mangas:[SManga], hasNextPage}` | yes |
| 6 | `getSearchManga(page, query, filters)` (SourceMutation.kt:319-323, manga/impl/Search.kt:28,39) | i32, str, FilterList -> MangasPage | yes, if the filters are sent as changes (see §3) |
| 7 | `getFilterList()` (SourceType.kt:83,307; Search.kt:50,173) | none -> list of `Filter` objects, mutable and possibly extension subclasses | as a description (`filterOf`, SourceType.kt:206-253), not as objects |
| 8 | `getMangaUpdate(manga, chapters, fetchDetails, fetchChapters)` (manga/impl/Manga.kt:137-142). Default: `fetchMangaDetails` and `fetchChapterList` run in parallel, and the input values are returned when a flag is off (source/CatalogueSource.kt:34-44) | SManga, [SChapter], bool, bool -> `SMangaUpdate{manga, chapters}` | yes |
| 9 | `HttpSource.getMangaUrl(SManga)` in `runCatching` (Manga.kt:231-247) | SManga -> str | yes |
| 10 | `HttpSource.prepareNewChapter(chapter, manga)` for each chapter, which mutates it in place (manga/impl/Chapter.kt:154-155) | SChapter, SManga -> SChapter (mutated) | yes, returned as the new value |
| 11 | `HttpSource.getChapterUrl(chapter)` for each chapter, in `runCatching`, after the server renumbered and sanitized it (Chapter.kt:197-199) | SChapter -> str or null | yes; batch it |
| 12 | `getPageList(SChapter)` (manga/impl/chapter/ChapterForDownload.kt:98-109). The result is re-indexed by position and `uri` is dropped | SChapter -> [Page{index,url,imageUrl}] | yes |
| 13 | `HttpSource.getImageUrl(page)`, only when `imageUrl == null` (manga/impl/Page.kt:48-56,126-133) | Page -> str | yes |
| 14 | `HttpSource.getImage(page)`, an OkHttp `Response` streamed with progress through `Page.update` (HttpSource.kt:421-424, source/model/Page.kt:17-28, Page.kt:141; progress is used at manga/impl/download/fileProvider/ChaptersFilesProvider.kt:150-165) | Page -> byte stream, Content-Type, progress 0..100 or -1 | as a file handoff or a side channel; bytes do not fit JSON |
| 15 | Thumbnail: `source.client.newCall(GET(url, source.headers, FORCE_NETWORK))`. On 410/301/404/522/523 or host-unreachable, the server refreshes the URL through #8 and tries once more (Manga.kt:394-439) | url -> bytes plus HTTP status | as a file handoff; the error must carry the HTTP code |
| 16 | Preferences read: `PreferenceScreen(context)` with `sharedPreferences = source.sourcePreferences()`, then `setupPreferenceScreen(screen)`. The screen is stored in `preferenceScreenMap[sourceId]` (Source.kt:109-124) | none -> [Preference] mapped by `preferenceOf` (SourceType.kt:363-460+) | as data, but the host must keep the live screen |
| 17 | Preferences write: `screen.preferences[position]`, skipped if disabled, then `pref.saveNewValue(v)` and `pref.callChangeListener(v)` (the extension's lambda), then `unregisterSource` (Source.kt:137-156, SourceMutation.kt:357-401) | position plus a typed value -> the new preference list | yes |
| 18 | APK -> JAR, package info and signature (PackageTools.kt:60,102,147); `loadExtensionSources` (Extension.kt:454-476) | path -> jar path, manifest metadata, list of {id,name,lang} | yes |
| 19 | WebView: the `/api/v1/webview` WS carries JSON messages from the client (loadUrl, resize, event, paste, copy, ping, frameReceived) and **binary JPEG frames** to it (global/impl/WebView.kt:61-171, global/controller/WebViewController.kt:67-78). The KCEF browser copies cookies from and back to `networkHelper.cookieStore` (global/impl/KcefWebView.kt:320-333,390-426) | events -> frames | the JSON part yes; frames need a binary channel |

Calls that stay on the Rust side and never reach an extension:
- `LocalSource` (id 0, eu/kanade/tachiyomi/source/local/) and `StubSource` (manga/impl/util/source/StubSource.kt) belong to the server.
- Trackers, the extension store, KOReader/SyncYomi, AppUpdate, the WebUI updater and extension icons use `network.client`, but no source code (Extension.kt:784-797, manga/impl/extension/ExtensionStoreService.kt:50-247, manga/impl/track/tracker/Tracker.kt:18).

Network inside the host, which extensions use without any server call:
- `NetworkHelper.client`: a persistent cookie jar, 30 s connect/read timeouts, a 2 min call timeout, a 5 MiB temp cache, the UA interceptor and `CloudflareInterceptor` with the FlareSolverr fallback (NetworkHelper.kt:69-125, network/interceptor/CloudflareInterceptor.kt:39-422).
- `JavaScriptEngine` (network/JavaScriptEngine.kt:11-22).
- `HttpSource.headers` (HttpSource.kt:73,110-113).

**REST v1:** rg finds no route that reaches `Search.getFilterList`, `Search.setFilter` or `Source.getSourcePreferences`. In this tree only GraphQL exposes filters and preferences, so the Jackson `FilterObject`/`PreferenceObject` paths (Search.kt:57-108, Source.kt:94-107) look dead. Confirm this against the route table before porting.

## 3. Proposed JSON-RPC surface

The protocol is JSON-RPC 2.0 (https://www.jsonrpc.org/specification): a request has `jsonrpc`, `method`, `params` and `id`; a notification has no `id`; an error is `{code, message, data?}`.

The spec does not define framing. Use **one JSON object per line** (UTF-8, `\n`-terminated; serializers escape newlines inside strings).

The host must answer requests concurrently and out of order. The server runs several source calls at once (the parallel details and chapters fetch in CatalogueSource.kt:39-43, and downloads).

Shared value shapes. Field names follow the Kotlin model, so the host can use plain kotlinx serialization.

```jsonc
SManga   {"url":str,"title":str|null,"thumbnail_url":str|null,"artist":str|null,"author":str|null,
          "description":str|null,"genre":str|null,"status":int,"update_strategy":"ALWAYS_UPDATE"|"ONLY_FETCH_ONCE",
          "initialized":bool,"memo":{}}                                   // SManga.kt, SMangaImpl.kt
SChapter {"url":str,"name":str,"chapter_number":f32,"scanlator":str|null,"date_upload":i64ms,"memo":{}} // SChapter.kt
Page     {"index":int,"url":str,"imageUrl":str|null}                      // model/Page.kt
MangasPage {"mangas":[SManga],"hasNextPage":bool}
Filter   {"type":"Header"|"Separator","name":str}
       | {"type":"Select","name":str,"values":[str],"default":int}          // displayValues = values.map(toString)
       | {"type":"Text","name":str,"default":str} | {"type":"CheckBox","name":str,"default":bool}
       | {"type":"TriState","name":str,"default":"IGNORE"|"INCLUDE"|"EXCLUDE"}
       | {"type":"Sort","name":str,"values":[str],"default":{"index":int,"ascending":bool}|null}
       | {"type":"Group","name":str,"filters":[Filter]}                     // SourceType.kt:150-253
FilterChange {"position":int,"selectState"?:int,"textState"?:str,"checkBoxState"?:bool,
              "triState"?:"IGNORE"|"INCLUDE"|"EXCLUDE","sortState"?:{"index","ascending"},"groupChange"?:FilterChange} // SourceType.kt:293-301
Preference = one of SwitchPreference|CheckBoxPreference|EditTextPreference|ListPreference|MultiSelectListPreference
             with the fields in SourceType.kt:365-422, plus "type"
SourceInfo {"id":i64,"name":str,"lang":str,"supportsLatest":bool,"isConfigurable":bool,"displayName":str,
            "baseUrl":str|null,"homeUrl":str|null}
```

Methods (`sourceId` is an i64):

| Method | Params | Result |
|---|---|---|
| `host.hello` | `{protocol:1, dataRoot, extensionsRoot, flareSolverr…}` | `{protocol, hostVersion}` |
| `apk.inspect` | `{apkPath}` | `{pkgName, versionName, versionCode, label, reqFeatures, metaData:{k:v}, signatureHash}` |
| `apk.toJar` | `{apkPath, jarPath}` | `{jarPath, assetsDir, iconPath?}` (dex2jar plus prepareJarAndIcons) |
| `ext.load` | `{jarPath, className}` | `[SourceInfo]` (registers instances) |
| `ext.unload` | `{jarPath, sourceIds}` | `null` (closes the classloader) |
| `source.info` | `{sourceId}` | `SourceInfo` (loads the jar lazily, from the Rust-supplied `jarPath, className`) |
| `source.popular` / `source.latest` | `{sourceId, page}` | `MangasPage` |
| `source.search` | `{sourceId, page, query, filters:[FilterChange]}` | `MangasPage`; the host applies the changes to a **fresh** `getFilterList()`, as SourceType.kt:303-310 does |
| `source.filters` | `{sourceId}` | `[Filter]` |
| `source.mangaUpdate` | `{sourceId, manga, chapters, fetchDetails, fetchChapters}` | `{manga, chapters}` |
| `source.prepareChapters` | `{sourceId, manga, chapters}` | `[SChapter]` (after prepareNewChapter) |
| `source.urls` | `{sourceId, manga?, chapters?}` | `{mangaUrl:str|null, chapterUrls:[str|null]}` (each in runCatching) |
| `source.pageList` | `{sourceId, chapter}` | `[Page]` |
| `source.imageUrl` | `{sourceId, page}` | `str` |
| `source.fetchImage` | `{sourceId, page, destPath, progressToken?}` | `{contentType, bytes}`; the body goes to `destPath` |
| `source.fetchThumbnail` | `{sourceId, url, destPath}` | `{contentType, bytes}` (source.client, source.headers, no cache) |
| `source.preferences` | `{sourceId}` | `[Preference]` (rebuilds and keeps the screen) |
| `source.setPreference` | `{sourceId, position, value: bool|str|[str]}` | `[Preference]` (evicts the instance) |
| `webview.open/close` | `{}` | `{wsUrl}` (see Recommendation) |
| notification `progress` (host -> app) | `{progressToken, percent}` | none |
| notification `log` (host -> app) | `{level, msg}` | none |

Errors:
- `-32001` HTTP error, with `data:{httpCode}` (needed for #15)
- `-32002` IO error, with `data:{hostUnreachable:bool}` (Manga.kt:431-437)
- `-32003` source not found or failed to load
- `-32004` unsupported operation (the Kotlin defaults throw `UnsupportedOperationException`, HttpSource.kt)
- `-32000` any other exception, with `data:{class, message}`

## 4. State that must live in the host

1. **Classloaders and instances:** `jarLoaderMap` and `sourceCache`, keyed by jar path and source id. Rust owns the database, so it passes `jarPath` and `className` (from `ExtensionTable`) when the host lacks an instance. Otherwise the host would need database access.
2. **Cookie jar:** `PersistentCookieStore` lives in SharedPreferences `"cookie_store"` (network/PersistentCookieStore.kt:20). That is `<root>/settings/cookie_store.xml`, a Java Properties file (AndroidCompat/.../sharedprefs/JavaSharedPreferences.kt:61-66). OkHttp, `java.net.CookieHandler` (NetworkHelper.kt:42-47), KCEF and FlareSolverr all share it. Only one process may write it.
3. **The User-Agent StateFlow** and the Cloudflare inflight state (NetworkHelper.kt:51-66, CloudflareInterceptor.kt:187).
4. **Source preferences:** `settings/source_<id>.xml` (ConfigurableSource.kt:22, CustomContext.java:166-172) and the live `preferenceScreenMap`, whose change listeners are extension closures (Source.kt:100,118; AndroidCompat/.../androidx/preference/Preference.java:23,40).
5. **KCEF browser**, the WebView driver and the frame ack counter (WebView.kt:20-46).
6. **The 5 MiB OkHttp cache dir** and the QuickJS engine.

Not host state: the filter-list cache in `Search.filterListCache`. GraphQL reads a fresh list on every call, so the host can stay stateless for filters.

## 5. Rust `Source` trait

Rust 1.75+ `async fn` in traits is not dyn-compatible (https://blog.rust-lang.org/2023/12/21/async-fn-rpit-in-traits.html). Since we need `Arc<dyn Source>`, use the `async-trait` crate (https://docs.rs/async-trait), or return `Pin<Box<dyn Future>>` by hand.

```rust
#[async_trait::async_trait]
pub trait Source: Send + Sync {
    fn info(&self) -> &SourceInfo;                       // id, name, lang, supports_latest, is_configurable, display_name, base_url, home_url
    async fn popular(&self, page: i32) -> Result<MangasPage, SourceError>;
    async fn latest(&self, page: i32) -> Result<MangasPage, SourceError>;
    async fn search(&self, page: i32, query: &str, filters: &[FilterChange]) -> Result<MangasPage, SourceError>;
    async fn filters(&self) -> Result<Vec<Filter>, SourceError>;
    async fn manga_update(&self, m: SManga, ch: Vec<SChapter>, details: bool, chapters: bool) -> Result<SMangaUpdate, SourceError>;
    async fn prepare_chapters(&self, m: &SManga, ch: Vec<SChapter>) -> Result<Vec<SChapter>, SourceError> { Ok(ch) }
    async fn urls(&self, m: Option<&SManga>, ch: &[SChapter]) -> Result<(Option<String>, Vec<Option<String>>), SourceError>;
    async fn page_list(&self, ch: &SChapter) -> Result<Vec<Page>, SourceError>;
    async fn image_url(&self, p: &Page) -> Result<String, SourceError>;
    async fn fetch_image(&self, p: &Page, dest: &Path, progress: Option<ProgressTx>) -> Result<Fetched, SourceError>;
    async fn fetch_thumbnail(&self, url: &str, dest: &Path) -> Result<Fetched, SourceError>;
    async fn preferences(&self) -> Result<Vec<Preference>, SourceError> { Ok(vec![]) }
    async fn set_preference(&self, pos: usize, v: PrefValue) -> Result<Vec<Preference>, SourceError>;
}
pub enum SourceError { Http { code: u16 }, Io { host_unreachable: bool }, Unsupported, NotFound, Other(String) }
```

Implementations:
- `JvmSource`: holds an `id` and an `Arc<HostClient>`.
- `LocalSource` and `StubSource`: native.
- The user's own Rust extension later.

`GetSource` becomes a `DashMap<i64, Arc<dyn Source>>` with the same `or_null`/`or_stub` semantics.

## Semantic traps

1. **stdout pollution:** extensions and libraries may print to `System.out`, which would corrupt the protocol. At startup the host must keep the real stdout for RPC and call `System.setOut(System.err)`. rg finds no such redirect today.
2. **`SManga.title` is `lateinit`:** reading it uninitialized throws, and the server maps that to `""` (Manga.kt:202-207, SMangaImpl.kt). The host must serialize a missing title as `null` and not fail the whole call. `url` is lateinit too.
3. **`chapter_number` is a Kotlin `Float` (f32)** (SChapter.kt). Rust must keep `f32` through `ChapterRecognition`, or numbers like 10.1 shift. `date_upload` is in milliseconds.
4. **Source ids are full signed i64** (only `generateId` clears the sign bit; HttpSource.kt:97-110). They are exact in serde_json and kotlinx, but not in any JS tool reading the stream.
5. **`getMangaUpdate` falls back:** when a flag is false, the input manga or chapters come back unchanged, and the server may apply them anyway (Source.kt:70-76).
6. **Preference writes depend on order:** `setSourcePreference` uses `preferenceScreenMap[sourceId]!!`, so it throws if the screen was never read (Source.kt:144). It indexes by **position**, skips disabled prefs, runs the extension's listener, and then evicts the source. The host should rebuild the screen when it is missing. Eviction must also drop the filter list and headers cached in the instance.
7. **Filters apply to a fresh list**, by position, recursing for groups. A wrong-typed change throws (`Expected … state change at position`, SourceType.kt:316-360). `TriState` maps by ordinal (IGNORE=0, INCLUDE=1, EXCLUDE=2, Filter.kt:46-48). Any value outside 1 and 2 reads as IGNORE (SourceType.kt:231-235).
8. **`Select.values` are arbitrary objects:** only `toString()` survives (`displayValues`, Filter.kt:22). Sources whose `toString` is not stable cannot round-trip.
9. **`runCatching` swallows errors** around baseUrl, homeUrl, getMangaUrl and getChapterUrl, which become `null` (Source.kt:59, SourceType.kt:69-70, Manga.kt:231, Chapter.kt:197). `getSourceOrNull` swallows load errors and the stub takes over. A source missing from the list must stay silent.
10. **`getChapterUrl` runs after the server mutates** `chapter_number`, `name` and `scanlator` (Chapter.kt:154-199). Send the mutated chapters to `source.urls`.
11. **Thumbnail retry needs HTTP codes:** the server retries on 410/301/404/522/523 and on host-unreachable IO errors (Manga.kt:416-438). The RPC error must keep that distinction.
12. **User-Agent change evicts every source** except id 0 (NetworkHelper.kt:60-66). This is host-internal, but the Rust side must not cache `SourceInfo.displayName` or `baseUrl` forever.
13. **The cookie store is shared** with the server's own clients (trackers, SyncYomi) through `network.client`. If Rust uses reqwest for those, cookies that a Cloudflare solve set for a tracker domain no longer reach it. This is minor in practice.
14. **Image progress** is `-1` when the content length is unknown (Page.kt:22-27). Downloads sample it every 100 ms.
15. **The `imageUrl` write-back is lazy:** the server stores the result of `getImageUrl` in `PageTable` once (Page.kt:126-133). Keep that in Rust.

## Recommendation

1. **Process model:** build the host as a thin Kotlin `main` that reuses `AndroidCompat`, `eu.kanade.tachiyomi.*` (network plus source model), `PackageTools` and `KcefWebView` unchanged. Communicate over stdin/stdout with **newline-delimited JSON-RPC 2.0**, keep the real stdout and redirect `System.out` to stderr. Rust uses one `HostClient` with an id -> oneshot map and a supervisor that restarts the host and resends `ext.load` lazily.
2. **Bytes never go in JSON:** `fetchImage` and `fetchThumbnail` write to a `destPath` that Rust chooses (Rust already owns the cache dirs), and progress arrives as notifications. This keeps the stdio channel small and avoids base64.
3. **WebView:** the host runs its own WS on `127.0.0.1:<random port>` with a token, using the existing `WebView.kt` protocol unchanged. The axum app proxies `/api/v1/webview` (WS) to it after its own auth check (WebViewController.kt:68-69). Rust serves `Webview.jte` as a static page. JPEG frames then never touch stdio.
4. **The host owns** the cookie store, the source prefs (`settings/source_*.xml`, `cookie_store.xml`), the classloaders and the Cloudflare/FlareSolverr logic. **Rust owns** the database, APK download, the `ExtensionTable`/`SourceTable` writes (from `apk.inspect` and `ext.load` results), filter and preference GraphQL mapping (the shapes are already plain data), LocalSource and StubSource.
5. **Shape the trait around GraphQL**, not the deprecated REST `FilterObject`/`PreferenceObject` Jackson dumps. Those leak extension subclass fields and are not routed in this tree. Confirm this before cutting them.
6. **Gate cases to record:** search with each filter type, a preference round-trip (get, set, get), an install/update/uninstall cycle, the thumbnail 404 refresh path, and a page fetch with `imageUrl` null.
