# HTTP surface inventory (ADR-016)

Hand inventory of the original server's HTTP surface, built from the code at commit 4081b05f.
Paths are relative to the server root with no `server.subpath` set. Sources are relative to
`server/src/main/kotlin/suwayomi/tachidesk/`.

- **auth**: "yes" means the route is behind the `beforeMatched` auth check (JavalinSetup.kt:262) when
  `server.authMode` is not `NONE`. For GraphQL fields, "yes" means `@RequireAuth`, plus any `@RequirePermissions`.
  On a fresh data dir `authMode = NONE`, so every request runs as the built-in admin and no credentials are needed to record.
- **fixture**: the data the route needs to return a non-error answer (ADR-017: Local source 0 with "Fixture A", 3 CBZ chapters, and "Fixture B", 1 CBZ chapter; no extensions).
- **inputs**: names in `rust/app-cases/inputs.jsonl`. **existing cases**: names in `rust/app-cases/http/*.toml` that already cover the row.

## Recording order and assumed ids

`inputs.jsonl` is ordered and must be replayed in file order against one fresh data dir.
On a fresh dir the manga table is empty: Local-source manga are only inserted when the source is browsed.
The first three inputs (`gql-setup-*`) browse source 0 and fetch both mangas with their chapters. The inputs after them assume:
manga 1 = Fixture A, manga 2 = Fixture B (Local source sorts by title), chapters 1-3 = Fixture A (chapter index 1-3), chapter 4 = Fixture B, default category id 0,
and the first created category id 1. Error paths use id 999999.

## REST (/api/v1)

| kind | method | path | source | auth | fixture | inputs | existing cases |
|---|---|---|---|---|---|---|---|
| REST | GET | `/api/v1/settings/about` | global/GlobalAPI.kt:19 | yes | none | rest-settings-about-post-wrong-method | about |
| REST | GET | `/api/v1/webview` | global/GlobalAPI.kt:22 | yes (SIMPLE_LOGIN redirects) | none | rest-webview, rest-webview-lang-de |  |
| WebSocket | WS | `/api/v1/webview` | global/GlobalAPI.kt:23 | yes (requireUser on connect) | none | rest-webview-ws-upgrade-attempt |  |
| REST | GET | `/api/v1/extension/icon/{pkgName}` | manga/MangaAPI.kt:46 | yes | extension (none installed: error path only) | rest-extension-icon-unknown |  |
| REST | GET | `/api/v1/manga/{mangaId}/thumbnail` | manga/MangaAPI.kt:50 | yes | manga | rest-manga-thumbnail-1, rest-manga-thumbnail-opds, rest-manga-thumbnail-unknown, rest-manga-thumbnail-bad-id |  |
| REST | GET | `/api/v1/manga/{mangaId}/chapter/{chapterIndex}/page/{index}` | manga/MangaAPI.kt:52 | yes | chapter | rest-manga-page-1-1-0, rest-manga-page-progress, rest-manga-page-format-png, rest-manga-page-out-of-range, rest-manga-page-unknown-chapter, rest-manga-page-unknown-manga, rest-manga-page-bad-index |  |
| REST | GET | `/api/v1/chapter/{chapterId}/download` | manga/MangaAPI.kt:56 | yes | chapter | rest-chapter-download-1, rest-chapter-download-mark-read, rest-chapter-download-unknown, rest-chapter-download-wrong-method |  |
| REST | HEAD | `/api/v1/chapter/{chapterId}/download` | manga/MangaAPI.kt:57 | yes | chapter | rest-chapter-download-head-1, rest-chapter-download-head-unknown |  |
| REST | GET | `/api/v1/track/{trackerId}/thumbnail` | manga/MangaAPI.kt:61 | yes | none (bundled tracker icons) | rest-track-thumbnail-1, rest-track-thumbnail-unknown |  |

## OPDS (/api/opds/v1.2)

| kind | method | path | source | auth | fixture | inputs | existing cases |
|---|---|---|---|---|---|---|---|
| OPDS | GET | `/api/opds/v1.2` | opds/OpdsAPI.kt:11 | yes (basic fallback) | none | opds-root, opds-root-lang-de, opds-root-wrong-method |  |
| OPDS | GET | `/api/opds/v1.2/search` | opds/OpdsAPI.kt:14 | yes (basic fallback) | none | opds-search |  |
| OPDS | GET | `/api/opds/v1.2/history` | opds/OpdsAPI.kt:17 | yes (basic fallback) | manga | opds-history |  |
| OPDS | GET | `/api/opds/v1.2/library-updates` | opds/OpdsAPI.kt:20 | yes (basic fallback) | manga | opds-library-updates |  |
| OPDS | GET | `/api/opds/v1.2/explore` | opds/OpdsAPI.kt:24 | yes (basic fallback) | none | opds-explore |  |
| OPDS | GET | `/api/opds/v1.2/explore/source/{sourceId}` | opds/OpdsAPI.kt:28 | yes (basic fallback) | manga | opds-explore-source-local, opds-explore-source-unknown, opds-explore-source-bad-id, opds-explore-source-local-sort-filter |  |
| OPDS | GET | `/api/opds/v1.2/library/series` | opds/OpdsAPI.kt:34 | yes (basic fallback) | manga | opds-library-series, opds-library-series-query, opds-library-series-page-2, opds-library-series-author-title |  |
| OPDS | GET | `/api/opds/v1.2/library/sources` | opds/OpdsAPI.kt:37 | yes (basic fallback) | manga | opds-library-sources |  |
| OPDS | GET | `/api/opds/v1.2/library/categories` | opds/OpdsAPI.kt:40 | yes (basic fallback) | manga | opds-library-categories |  |
| OPDS | GET | `/api/opds/v1.2/library/genres` | opds/OpdsAPI.kt:43 | yes (basic fallback) | manga | opds-library-genres |  |
| OPDS | GET | `/api/opds/v1.2/library/statuses` | opds/OpdsAPI.kt:46 | yes (basic fallback) | manga | opds-library-statuses |  |
| OPDS | GET | `/api/opds/v1.2/library/languages` | opds/OpdsAPI.kt:49 | yes (basic fallback) | manga | opds-library-languages |  |
| OPDS | GET | `/api/opds/v1.2/source/{sourceId}` | opds/OpdsAPI.kt:55 | yes (basic fallback) | manga | opds-source-local, opds-source-unknown |  |
| OPDS | GET | `/api/opds/v1.2/category/{categoryId}` | opds/OpdsAPI.kt:60 | yes (basic fallback) | manga | opds-category-default, opds-category-unknown |  |
| OPDS | GET | `/api/opds/v1.2/genre/{genre}` | opds/OpdsAPI.kt:65 | yes (basic fallback) | manga | opds-genre |  |
| OPDS | GET | `/api/opds/v1.2/status/{statusId}` | opds/OpdsAPI.kt:70 | yes (basic fallback) | manga | opds-status-0, opds-status-bad |  |
| OPDS | GET | `/api/opds/v1.2/language/{langCode}` | opds/OpdsAPI.kt:75 | yes (basic fallback) | manga | opds-language-en |  |
| OPDS | GET | `/api/opds/v1.2/series/{seriesId}/chapters` | opds/OpdsAPI.kt:81 | yes (basic fallback) | manga | opds-series-1-chapters, opds-series-1-chapters-sorted, opds-series-unknown-chapters, opds-unknown-subpath |  |
| OPDS | GET | `/api/opds/v1.2/series/{seriesId}/chapter/{chapterIndex}/metadata` | opds/OpdsAPI.kt:85 | yes (basic fallback) | manga | opds-series-1-chapter-1-metadata, opds-series-chapter-unknown-metadata, opds-series-unknown-chapter-metadata |  |

## GraphQL transport

| kind | method | path | source | auth | fixture | inputs | existing cases |
|---|---|---|---|---|---|---|---|
| GraphQL | POST | `/api/graphql` | graphql/GraphQL.kt:18 | yes (per field, see below) | none | graphql-introspection, graphql-wrong-content-type, graphql-no-content-type, graphql-invalid-json, graphql-empty-body, graphql-syntax-error, graphql-unknown-field, graphql-empty-query, graphql-variables-and-operation-name, graphql-missing-variable, graphql-batch-array, graphql-form-urlencoded, graphql-multipart-no-file | graphql-about-server, graphql-typename, trap-007-post-api, trap-012-post-api |
| WebSocket | WS | `/api/graphql (graphql-transport-ws / graphql-ws)` | graphql/GraphQL.kt:19 | yes (BASIC_AUTH before upgrade; per field) | none | graphql-ws-get-without-upgrade |  |
| GraphQL | GET | `/api/graphql (playground HTML)` | graphql/GraphQL.kt:22 | yes | none | graphql-playground, graphql-wrong-method-put, graphql-wrong-method-delete |  |
| GraphQL | GET | `/api/graphql/files/backup/{file}` | graphql/GraphQL.kt:25 | yes | none (file name comes from createBackup url, volatile) | graphql-files-backup-unknown, graphql-files-backup-traversal |  |

## Core, static and WebUI

| kind | method | path | source | auth | fixture | inputs | existing cases |
|---|---|---|---|---|---|---|---|
| Core | GET | `/login.html` | server/JavalinSetup.kt:202 | no | none | core-login-page |  |
| Core | POST | `/login.html` | server/JavalinSetup.kt:219 | no | none | core-login-post-no-csrf, core-login-post-empty |  |
| Static | GET | `/* (WebUI static files from webUIServe)` | server/util/WebInterfaceManager.kt:179 | yes, except /*.png|jpg|ico at root, manifest.json, site.webmanifest | none; needs WebUI files: on a fresh dir with webUIEnabled the server downloads the WebUI at startup (network: disable webUI or pre-seed it) | static-root, static-favicon, static-manifest |  |
| Static | GET | `SPA fallback -> index.html for unmatched non-API paths` | server/util/WebInterfaceManager.kt:189 | yes | same as above | static-spa-deep-link | trap-001-get-rust-anything-missin |
| Core | OPTIONS | `CORS preflight / reflectClientOrigin (any path)` | server/JavalinSetup.kt:127 | no | none | cors-preflight-graphql, cors-simple-origin-about |  |
| Core | ANY | `unmatched /api/* -> 404 (after-handler)` | server/JavalinSetup.kt:146 | yes | none | api-unknown-v1-post, api-v2-unknown | unknown-api, trap-002..trap-073 (all except 007, 012) |

## GraphQL operations

Field names are the Kotlin function names, which is how graphql-kotlin exposes them. Classes are registered in graphql/server/TachideskGraphQLSchema.kt:112-157.
Count: 37 queries, 92 mutations, 6 subscriptions.

| kind | operation | source | auth | fixture | inputs | existing cases | note |
|---|---|---|---|---|---|---|---|
| mutation | restoreBackup | graphql/mutations/BackupMutation.kt:40 | yes | none | gql-restore-backup-null-upload |  | restore from file is destructive + needs upload; only null-upload error path |
| mutation | createBackup | graphql/mutations/BackupMutation.kt:94 | yes | none | gql-create-backup |  |  |
| mutation | setCategoryMeta | graphql/mutations/CategoryMutation.kt:50 | yes | manga | gql-set-category-meta |  |  |
| mutation | deleteCategoryMeta | graphql/mutations/CategoryMutation.kt:75 | yes | manga | gql-delete-category-meta |  |  |
| mutation | setCategoryMetas | graphql/mutations/CategoryMutation.kt:131 | yes | manga | gql-set-category-metas |  |  |
| mutation | deleteCategoryMetas | graphql/mutations/CategoryMutation.kt:192 | yes | manga | gql-delete-category-metas |  |  |
| mutation | updateCategory | graphql/mutations/CategoryMutation.kt:328 | yes | manga | gql-update-category, gql-update-category-unknown |  |  |
| mutation | updateCategories | graphql/mutations/CategoryMutation.kt:354 | yes | none | gql-update-categories |  |  |
| mutation | updateCategoryOrder | graphql/mutations/CategoryMutation.kt:389 | yes | manga | gql-update-category-order, gql-update-category-order-bad-position |  |  |
| mutation | createCategory | graphql/mutations/CategoryMutation.kt:432 | yes | manga | gql-create-category, gql-create-category-empty-name, gql-create-category-duplicate |  |  |
| mutation | deleteCategory | graphql/mutations/CategoryMutation.kt:496 | yes | manga | gql-delete-category, gql-delete-category-default, gql-delete-category-unknown |  |  |
| mutation | updateMangaCategories | graphql/mutations/CategoryMutation.kt:601 | yes | manga | gql-update-manga-categories |  |  |
| mutation | updateMangasCategories | graphql/mutations/CategoryMutation.kt:628 | yes | manga | gql-update-mangas-categories |  |  |
| mutation | updateChapter | graphql/mutations/ChapterMutation.kt:125 | yes | chapter | gql-update-chapter, gql-update-chapter-unknown |  |  |
| mutation | updateChapters | graphql/mutations/ChapterMutation.kt:152 | yes | chapter | gql-update-chapters |  |  |
| mutation | fetchChapters (deprecated) | graphql/mutations/ChapterMutation.kt:188 | yes | chapter | gql-fetch-chapters-1, gql-fetch-chapters-unknown |  |  |
| mutation | setChapterMeta | graphql/mutations/ChapterMutation.kt:226 | yes | chapter | gql-set-chapter-meta |  |  |
| mutation | deleteChapterMeta | graphql/mutations/ChapterMutation.kt:251 | yes | chapter | gql-delete-chapter-meta |  |  |
| mutation | setChapterMetas | graphql/mutations/ChapterMutation.kt:313 | yes | chapter | gql-set-chapter-metas |  |  |
| mutation | deleteChapterMetas | graphql/mutations/ChapterMutation.kt:375 | yes | chapter | gql-delete-chapter-metas |  |  |
| mutation | fetchChapterPages | graphql/mutations/ChapterMutation.kt:459 | yes | chapter | gql-fetch-chapter-pages-1, gql-fetch-chapter-pages-unknown |  |  |
| mutation | deleteDownloadedChapters | graphql/mutations/DownloadMutation.kt:40 | yes | chapter | gql-delete-downloaded-chapters-unknown |  |  |
| mutation | deleteDownloadedChapter | graphql/mutations/DownloadMutation.kt:75 | yes | chapter | gql-delete-downloaded-chapter-unknown |  |  |
| mutation | enqueueChapterDownloads | graphql/mutations/DownloadMutation.kt:113 | yes + DOWNLOAD_CHAPTERS | chapter | gql-enqueue-chapter-downloads |  |  |
| mutation | enqueueChapterDownload | graphql/mutations/DownloadMutation.kt:154 | yes + DOWNLOAD_CHAPTERS | chapter | gql-enqueue-chapter-download-unknown, gql-enqueue-chapter-download |  |  |
| mutation | dequeueChapterDownloads | graphql/mutations/DownloadMutation.kt:196 | yes + DOWNLOAD_CHAPTERS | chapter | gql-dequeue-chapter-downloads |  |  |
| mutation | dequeueChapterDownload | graphql/mutations/DownloadMutation.kt:239 | yes + DOWNLOAD_CHAPTERS | chapter | gql-dequeue-chapter-download |  |  |
| mutation | startDownloader | graphql/mutations/DownloadMutation.kt:281 | yes + DOWNLOAD_CHAPTERS | chapter | gql-start-downloader |  |  |
| mutation | stopDownloader | graphql/mutations/DownloadMutation.kt:314 | yes + DOWNLOAD_CHAPTERS | chapter | gql-stop-downloader, gql-stop-downloader-again |  |  |
| mutation | clearDownloader | graphql/mutations/DownloadMutation.kt:342 | yes + DOWNLOAD_CHAPTERS | chapter | gql-clear-downloader |  |  |
| mutation | reorderChapterDownload | graphql/mutations/DownloadMutation.kt:372 | yes + DOWNLOAD_CHAPTERS | chapter | gql-reorder-chapter-download |  |  |
| mutation | reorderChapterDownloads | graphql/mutations/DownloadMutation.kt:399 | yes + DOWNLOAD_CHAPTERS | chapter | gql-reorder-chapter-downloads |  |  |
| mutation | updateExtension | graphql/mutations/ExtensionMutation.kt:101 | yes | extension (none installed) | gql-update-extension-unknown |  | install/update downloads APK; only unknown-pkg error path |
| mutation | updateExtensions | graphql/mutations/ExtensionMutation.kt:130 | yes | extension (none installed) | gql-update-extensions-empty |  |  |
| mutation | fetchExtensions | graphql/mutations/ExtensionMutation.kt:168 | yes | extension (none installed) | - |  | needs network: skip (fetches extension repo index) |
| mutation | installExternalExtension | graphql/mutations/ExtensionMutation.kt:220 | yes + INSTALL_EXTERNAL_EXTENSIONS | extension (none installed) | gql-install-external-extension-null-upload |  | needs multipart upload of an APK fixture; only null-upload error path |
| mutation | addExtensionStore | graphql/mutations/ExtensionStoreMutation.kt:36 | yes + MANAGE_EXTENSION_STORES | extension (none installed) | - |  | needs network: skip (fetches store index URL) |
| mutation | removeExtensionStore | graphql/mutations/ExtensionStoreMutation.kt:70 | yes + MANAGE_EXTENSION_STORES | extension (none installed) | gql-remove-extension-store-unknown |  |  |
| mutation | clearCachedImages | graphql/mutations/ImageMutation.kt:31 | yes + MANAGE_CACHE | none | gql-clear-cached-images |  |  |
| mutation | updateWebUI | graphql/mutations/InfoMutation.kt:29 | yes | none | - |  | needs network: skip (downloads WebUI zip) |
| mutation | resetWebUIUpdateStatus | graphql/mutations/InfoMutation.kt:63 | yes | none | gql-reset-webui-update-status |  |  |
| mutation | connectKoSyncAccount | graphql/mutations/KoreaderSyncMutation.kt:32 | yes | chapter | - |  | needs network: skip (contacts KOReader sync server) |
| mutation | logoutKoSyncAccount | graphql/mutations/KoreaderSyncMutation.kt:52 | yes | chapter | gql-logout-ko-sync-account |  |  |
| mutation | pushKoSyncProgress | graphql/mutations/KoreaderSyncMutation.kt:77 | yes | chapter | gql-push-ko-sync-progress-not-configured |  |  |
| mutation | pullKoSyncProgress | graphql/mutations/KoreaderSyncMutation.kt:114 | yes | chapter | gql-pull-ko-sync-progress-not-configured |  |  |
| mutation | updateManga | graphql/mutations/MangaMutation.kt:115 | yes | manga | gql-update-manga-in-library, gql-update-manga-unknown |  |  |
| mutation | updateMangas | graphql/mutations/MangaMutation.kt:144 | yes | manga | gql-update-mangas-in-library |  |  |
| mutation | fetchManga (deprecated) | graphql/mutations/MangaMutation.kt:182 | yes | manga | gql-fetch-manga-1, gql-fetch-manga-unknown |  |  |
| mutation | fetchMangaAndChapters | graphql/mutations/MangaMutation.kt:221 | yes | chapter | gql-setup-fetch-manga-and-chapters-1, gql-setup-fetch-manga-and-chapters-2, gql-fetch-manga-and-chapters-unknown |  |  |
| mutation | setMangaMeta | graphql/mutations/MangaMutation.kt:286 | yes | manga | gql-set-manga-meta, gql-set-manga-meta-unknown-manga |  |  |
| mutation | deleteMangaMeta | graphql/mutations/MangaMutation.kt:311 | yes | manga | gql-delete-manga-meta |  |  |
| mutation | setMangaMetas | graphql/mutations/MangaMutation.kt:373 | yes | manga | gql-set-manga-metas |  |  |
| mutation | deleteMangaMetas | graphql/mutations/MangaMutation.kt:435 | yes | manga | gql-delete-manga-metas |  |  |
| mutation | setGlobalMeta | graphql/mutations/MetaMutation.kt:34 | yes | none | gql-set-global-meta |  |  |
| mutation | deleteGlobalMeta | graphql/mutations/MetaMutation.kt:57 | yes | none | gql-delete-global-meta, gql-delete-global-meta-unknown |  |  |
| mutation | setGlobalMetas | graphql/mutations/MetaMutation.kt:95 | yes | none | gql-set-global-metas |  |  |
| mutation | deleteGlobalMetas | graphql/mutations/MetaMutation.kt:128 | yes | none | gql-delete-global-metas |  |  |
| mutation | setSettings | graphql/mutations/SettingsMutation.kt:39 | yes | none | gql-set-settings, gql-set-settings-invalid-port |  |  |
| mutation | resetSettings | graphql/mutations/SettingsMutation.kt:69 | yes | none | - |  | destructive: skip (rewrites server.conf to defaults (would undo the recorder's port/webUI/auth settings); record only on a throwaway dir as the last request) |
| mutation | setSourceMeta | graphql/mutations/SourceMutation.kt:56 | yes | none (Local source 0) | gql-set-source-meta |  |  |
| mutation | deleteSourceMeta | graphql/mutations/SourceMutation.kt:81 | yes | none (Local source 0) | gql-delete-source-meta |  |  |
| mutation | setSourceMetas | graphql/mutations/SourceMutation.kt:141 | yes | none (Local source 0) | gql-set-source-metas |  |  |
| mutation | deleteSourceMetas | graphql/mutations/SourceMutation.kt:204 | yes | none (Local source 0) | gql-delete-source-metas |  |  |
| mutation | fetchSourceManga | graphql/mutations/SourceMutation.kt:291 | yes | manga | gql-setup-fetch-source-manga-local-popular, gql-fetch-source-manga-local-search, gql-fetch-source-manga-local-latest, gql-fetch-source-manga-unknown-source |  |  |
| mutation | updateSourcePreference | graphql/mutations/SourceMutation.kt:380 | yes + MANAGE_SOURCE_PREFERENCES | none (Local source 0) | gql-update-source-preference-local, gql-update-source-preference-unknown |  |  |
| mutation | startSync | graphql/mutations/SyncMutation.kt:19 | yes | none | gql-start-sync-disabled |  |  |
| mutation | loginTrackerOAuth | graphql/mutations/TrackMutation.kt:35 | yes | manga | - |  | needs network: skip (tracker OAuth) |
| mutation | loginTrackerCredentials | graphql/mutations/TrackMutation.kt:69 | yes | manga | - |  | needs network: skip (tracker login) |
| mutation | logoutTracker | graphql/mutations/TrackMutation.kt:101 | yes | manga | gql-logout-tracker-not-logged-in, gql-logout-tracker-unknown |  |  |
| mutation | bindTrack | graphql/mutations/TrackMutation.kt:139 | yes | manga | - |  | needs network: skip (fetches remote track entry) |
| mutation | bindTrackRecord | graphql/mutations/TrackMutation.kt:183 | yes | manga | gql-bind-track-record-unknown |  |  |
| mutation | fetchTrack | graphql/mutations/TrackMutation.kt:216 | yes | manga | gql-fetch-track-unknown |  |  |
| mutation | unbindTrack | graphql/mutations/TrackMutation.kt:254 | yes | manga | gql-unbind-track-unknown |  |  |
| mutation | trackProgress | graphql/mutations/TrackMutation.kt:290 | yes | manga | gql-track-progress-no-records |  |  |
| mutation | updateTrack | graphql/mutations/TrackMutation.kt:337 | yes | manga | gql-update-track-unknown |  |  |
| mutation | updateLibrary | graphql/mutations/UpdateMutation.kt:32 | yes | manga | gql-update-library |  |  |
| mutation | updateLibraryManga | graphql/mutations/UpdateMutation.kt:67 | yes | manga | gql-update-library-manga |  |  |
| mutation | updateCategoryManga | graphql/mutations/UpdateMutation.kt:102 | yes | manga | gql-update-category-manga |  |  |
| mutation | updateStop | graphql/mutations/UpdateMutation.kt:135 | yes | none | gql-update-stop |  |  |
| mutation | login | graphql/mutations/UserMutation.kt:49 | no | none | gql-login-wrong-credentials |  |  |
| mutation | refreshToken | graphql/mutations/UserMutation.kt:88 | no | none | gql-refresh-token-invalid |  |  |
| mutation | register | graphql/mutations/UserMutation.kt:111 | yes + MANAGE_USERS | none | gql-register-user, gql-register-user-duplicate |  |  |
| mutation | createRecoveryCode | graphql/mutations/UserMutation.kt:146 | yes + MANAGE_USERS | none | gql-create-recovery-code-unknown-user |  |  |
| mutation | createRegistrationCode | graphql/mutations/UserMutation.kt:174 | yes + MANAGE_USERS | none | gql-create-registration-code |  |  |
| mutation | revokeUserCode | graphql/mutations/UserMutation.kt:200 | yes + MANAGE_USERS | none | gql-revoke-user-code-unknown |  |  |
| mutation | redeemRecoveryCode | graphql/mutations/UserMutation.kt:222 | no | none | gql-redeem-recovery-code-invalid |  |  |
| mutation | redeemRegistrationCode | graphql/mutations/UserMutation.kt:260 | no | none | gql-redeem-registration-code-invalid |  |  |
| mutation | updateUser | graphql/mutations/UserMutation.kt:298 | yes + MANAGE_USERS | none | gql-update-user-unknown |  |  |
| mutation | setPassword | graphql/mutations/UserMutation.kt:368 | yes | none | gql-set-password-wrong-old |  |  |
| mutation | setUserSettings | graphql/mutations/UserSettingsMutation.kt:27 | yes | none | gql-set-user-settings, gql-set-user-settings-invalid |  |  |
| mutation | resetUserSettings | graphql/mutations/UserSettingsMutation.kt:77 | yes | none | gql-reset-user-settings |  |  |
| mutation | clearCookiesAndCache | graphql/mutations/WebviewMutation.kt:30 | yes + MANAGE_CACHE | none | gql-clear-cookies-and-cache |  |  |
| query | validateBackup | graphql/queries/BackupQuery.kt:31 | yes | none | gql-validate-backup-null-upload |  | needs multipart upload; only null-upload error path |
| query | restoreStatus | graphql/queries/BackupQuery.kt:44 | yes | none | gql-restore-status-unknown |  |  |
| query | category | graphql/queries/CategoryQuery.kt:50 | yes | manga | gql-category-default, gql-category-unknown |  |  |
| query | categories | graphql/queries/CategoryQuery.kt:140 | yes | manga | gql-categories |  |  |
| query | chapter | graphql/queries/ChapterQuery.kt:62 | yes | chapter | gql-chapter-1, gql-chapter-unknown |  |  |
| query | chapters | graphql/queries/ChapterQuery.kt:208 | yes | chapter | gql-chapters-manga-1, gql-chapters-all-paged, gql-chapters-bad-arg |  |  |
| query | downloadStatus | graphql/queries/DownloadQuery.kt:11 | yes | chapter | gql-download-status |  |  |
| query | extension | graphql/queries/ExtensionQuery.kt:55 | yes | extension (none installed) | gql-extension-unknown |  |  |
| query | extensions | graphql/queries/ExtensionQuery.kt:207 | yes | extension (none installed) | gql-extensions |  |  |
| query | extensionStore | graphql/queries/ExtensionStoreQuery.kt:41 | yes | extension (none installed) | gql-extension-store-unknown |  |  |
| query | extensionStores | graphql/queries/ExtensionStoreQuery.kt:110 | yes | extension (none installed) | gql-extension-stores |  |  |
| query | aboutServer | graphql/queries/InfoQuery.kt:31 | no | none | gql-about-server-full | graphql-about-server |  |
| query | checkForServerUpdates | graphql/queries/InfoQuery.kt:51 | yes | none | - |  | needs network: skip (GitHub release check) |
| query | aboutWebUI | graphql/queries/InfoQuery.kt:63 | yes | none | gql-about-webui |  |  |
| query | checkForWebUIUpdate | graphql/queries/InfoQuery.kt:69 | yes | none | - |  | needs network: skip (WebUI release check) |
| query | getWebUIUpdateStatus | graphql/queries/InfoQuery.kt:80 | yes | none | gql-get-webui-update-status |  |  |
| query | koSyncStatus | graphql/queries/KoreaderSyncQuery.kt:12 | yes | none | gql-ko-sync-status |  |  |
| query | manga | graphql/queries/MangaQuery.kt:64 | yes | manga | gql-manga-1, gql-manga-unknown, gql-manga-bad-id-type |  |  |
| query | mangas | graphql/queries/MangaQuery.kt:278 | yes | manga | gql-mangas, gql-mangas-filter-title |  |  |
| query | meta | graphql/queries/MetaQuery.kt:46 | yes | none | gql-meta-unknown |  |  |
| query | metas | graphql/queries/MetaQuery.kt:113 | yes | none | gql-metas |  |  |
| query | settings | graphql/queries/SettingsQuery.kt:11 | yes | none | gql-settings |  |  |
| query | source | graphql/queries/SourceQuery.kt:56 | yes | none (Local source 0) | gql-source-local, gql-source-unknown |  |  |
| query | sources | graphql/queries/SourceQuery.kt:154 | yes | none (Local source 0) | gql-sources |  |  |
| query | lastSyncStatus | graphql/queries/SyncQuery.kt:11 | yes | none | gql-last-sync-status |  |  |
| query | tracker | graphql/queries/TrackQuery.kt:52 | yes | manga | gql-tracker-1, gql-tracker-unknown |  |  |
| query | trackers | graphql/queries/TrackQuery.kt:136 | yes | manga | gql-trackers |  |  |
| query | trackRecord | graphql/queries/TrackQuery.kt:263 | yes | manga | gql-track-record-unknown |  |  |
| query | trackRecords | graphql/queries/TrackQuery.kt:415 | yes | manga | gql-track-records |  |  |
| query | searchTracker | graphql/queries/TrackQuery.kt:518 | yes | manga | gql-search-tracker-unknown-tracker |  | real search needs network; only unknown-tracker error path recorded |
| query | updateStatus (deprecated) | graphql/queries/UpdateQuery.kt:18 | yes | none | gql-update-status-deprecated |  |  |
| query | libraryUpdateStatus | graphql/queries/UpdateQuery.kt:24 | yes | none | gql-library-update-status |  |  |
| query | lastUpdateTimestamp | graphql/queries/UpdateQuery.kt:34 | yes | none | gql-last-update-timestamp |  |  |
| query | user | graphql/queries/UserQuery.kt:60 | yes | none | gql-user-self, gql-user-unknown |  |  |
| query | userCodes | graphql/queries/UserQuery.kt:70 | yes + MANAGE_USERS | none | gql-user-codes |  |  |
| query | users | graphql/queries/UserQuery.kt:203 | yes + MANAGE_USERS | none | gql-users |  |  |
| query | userSettings | graphql/queries/UserSettingsQuery.kt:9 | yes | none | gql-user-settings |  |  |
| subscription | downloadChanged (deprecated) | graphql/subscriptions/DownloadSubscription.kt:22 | yes | none | gql-sub-download-changed-over-http |  | real events need WS /api/graphql; HTTP POST records the error path |
| subscription | downloadStatusChanged | graphql/subscriptions/DownloadSubscription.kt:40 | yes | chapter | gql-sub-download-status-changed-over-http |  | real events need WS /api/graphql; HTTP POST records the error path |
| subscription | webUIUpdateStatusChange | graphql/subscriptions/InfoSubscription.kt:10 | yes | none | gql-sub-webui-update-status-change-over-http |  | real events need WS /api/graphql; HTTP POST records the error path |
| subscription | syncStatusChanged | graphql/subscriptions/SyncSubscription.kt:14 | yes | none | gql-sub-sync-status-changed-over-http |  | real events need WS /api/graphql; HTTP POST records the error path |
| subscription | updateStatusChanged (deprecated) | graphql/subscriptions/UpdateSubscription.kt:26 | yes | none | gql-sub-update-status-changed-over-http |  | real events need WS /api/graphql; HTTP POST records the error path |
| subscription | libraryUpdateStatusChanged | graphql/subscriptions/UpdateSubscription.kt:44 | yes | none | gql-sub-library-update-status-changed-over-http |  | real events need WS /api/graphql; HTTP POST records the error path |

## Not recorded as plain HTTP

- WebSocket rows (`/api/graphql`, `/api/v1/webview`) and all subscriptions need a WS-capable recorder. The inputs only record the HTTP side: an upgrade attempt without a WS client and `subscription` over POST.
- File uploads (`restoreBackup`, `validateBackup`, `installExternalExtension`) need multipart requests with a fixture file. Only the null-upload error path is recorded.
- Volatile output to normalize: `createBackup` url/file name, `createRegistrationCode` code/expiresAt, timestamps (`fetchedAt`, `lastUpdateTimestamp`, `aboutWebUI.updateTimestamp`), downloader/updater state (async).
