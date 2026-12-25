# Rust migration plan: Suwayomi-Server (Kotlin)

8 packages, 581 source files (53658 lines), 98 test files, 0 UI files, grouped into 120 units.

| Ready | Caution | Blocked | Keep in source language |
| ---: | ---: | ---: | ---: |
| 39 | 44 | 37 | 0 |

> 7 files had parse errors; their units are marked caution.

## Start here

Best first ports: safe to port (readiness) and worth porting (loops and string work, tests, size).

| # | Unit | Lines | Priority | Readiness | Tests | Bridge | Main risks |
| ---: | --- | ---: | ---: | ---: | ---: | --- | --- |
| 1 | `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/` | 980 | 22 | 34 | 0 | JNI | Integer width and overflow (29); Callback-shaped APIs (21); Dynamic typing (4) |

### `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/`

980 lines in 10 files, wave 6, priority 22, readiness 34, bridge **JNI**.

- 2 Maven dependencies not in the crate table: check them by hand.
- Imports `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/`, `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/settings/`, `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/util/`, `server/src/main/kotlin/suwayomi/tachidesk/server/settings/`: port them first, or port them together.
- No tests found: write characterization tests against the original code first.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- Integer width and overflow x29: `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsBackupSettingsHandlerGenerator.kt:61`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsBackupSettingsHandlerGenerator.kt:67`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsBackupSettingsHandlerGenerator.kt:74`
- Callback-shaped APIs x21: `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsBackupServerSettingsGenerator.kt:60`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsBackupSettingsHandlerGenerator.kt:83`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsBackupSettingsHandlerGenerator.kt:91`
- Dynamic typing x4: `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsBackupServerSettingsGenerator.kt:64`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsConfigFileGenerator.kt:85`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsGenerator.kt:45`
- Reflection and prototypes x3: `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsGenerator.kt:10`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsGenerator.kt:11`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsGenerator.kt:42`
- Null references x1: `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsGenerator.kt:45`
- Exceptions x14: `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/GenerateSettingsMain.kt:14`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsBackupServerSettingsGenerator.kt:88`, `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/SettingsBackupSettingsHandlerGenerator.kt:127`

## Order by package

Packages come after the workspace packages they use. Inside a package, port by wave: a unit's imports are in earlier waves.

### 1. AndroidCompat (`AndroidCompat`, portable, 2 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `AndroidCompat/src/main/java/io/requery/android/database/sqlite/` | ready | 6 | 100 | JNI | - |
| 0 | `AndroidCompat/src/main/java/rx.android.schedulers/` | caution | 12 | 96 | JNI | - |
| 0 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/res/` | ready | 19 | 96 | JNI | Class inheritance (2); Reflection and prototypes (1) |
| 0 | `AndroidCompat/src/main/java/android/preference/` | blocked | 12 | 92 | JNI | - |
| 0 | `AndroidCompat/src/main/java/androidx/core/net/` | blocked | 10 | 83 | JNI | - |
| 0 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/util/` | blocked | 73 | 82 | JNI | Callback-shaped APIs (1); Null references (1) |
| 0 | `AndroidCompat/src/main/java/kotlinx/coroutines/android/` | blocked | 109 | 72 | JNI | Concurrency (11); Null references (5) |
| 0 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/service/` | blocked | 52 | 62 | JNI | Hash iteration order (1); Reflection and prototypes (3) |
| 0 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/db/` | caution | 836 | 46 | JNI | Null references (171); Dynamic typing (31) |
| 0 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/webkit/` | blocked | 2209 | 0 | JNI | String offsets and slicing (4); Null references (94) |
| 1 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/config/` | ready | 57 | 86 | JNI | Class inheritance (3) |
| 1 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/io/sharedprefs/` | blocked | 318 | 44 | JNI | Concurrency (12); Dynamic typing (10) |
| 2 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/io/` | ready | 30 | 100 | JNI | - |
| 2 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/info/` | blocked | 14 | 88 | JNI | Class inheritance (1) |
| 3 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/pm/` | blocked | 197 | 37 | JNI | Integer width and overflow (3); Reflection and prototypes (2) |
| 4 | `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/` | blocked | 56 | 61 | JNI | Callback-shaped APIs (1) |

### 2. AndroidCompat/Config (`AndroidCompat/Config`, portable, 0 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `AndroidCompat/Config/src/main/java/xyz/nulldev/ts/config/util/` | caution | 5 | 95 | JNI | Exceptions (1) |
| 0 | `AndroidCompat/Config/src/main/java/xyz/nulldev/ts/config/` | caution | 315 | 39 | JNI | Dynamic typing (10); Reflection and prototypes (4) |

### 3. buildSrc (`buildSrc`, portable, 0 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `buildSrc/src/main/kotlin/Constants.kt` | ready | 21 | 97 | JNI | Callback-shaped APIs (1) |

### 4. server (`server`, portable, 96 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `server/src/main/kotlin/suwayomi/tachidesk/opds/constants/` | ready | 31 | 100 | JNI | - |
| 0 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/myanimelist/dto/` | ready | 107 | 90 | JNI | Null references (6); Division and modulo (2) |
| 0 | `server/src/main/kotlin/suwayomi/tachidesk/i18n/` | ready | 38 | 88 | JNI | Null references (2) |
| 0 | `server/src/main/kotlin/suwayomi/tachidesk/global/model/table/` | ready | 75 | 87 | JNI | Class inheritance (7) |
| 0 | `server/src/main/kotlin/eu/kanade/tachiyomi/util/chapter/` | ready | 115 | 83 | JNI | Regex features the `regex` crate lacks (2); Null references (3) |
| 0 | `server/src/main/kotlin/suwayomi/tachidesk/server/database/trigger/` | ready | 194 | 78 | JNI | Class inheritance (15); Null references (11) |
| 0 | `server/src/main/kotlin/eu/kanade/tachiyomi/util/storage/` | ready | 106 | 76 | JNI | String offsets and slicing (1); Callback-shaped APIs (3) |
| 0 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/lang/` | caution | 57 | 76 | JNI | Concurrency (3); Class inheritance (1) |
| 0 | `server/src/main/kotlin/eu/kanade/tachiyomi/util/` | blocked | 26 | 73 | JNI | Null references (3); Integer width and overflow (1) |
| 0 | `server/src/main/kotlin/eu/kanade/tachiyomi/util/lang/` | caution | 106 | 72 | JNI | Concurrency (9); Integer width and overflow (4) |
| 0 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/network/` | caution | 84 | 48 | JNI | Dynamic typing (3); Class inheritance (2) |
| 0 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/storage/` | caution | 371 | 41 | JNI | String offsets and slicing (1); Null references (6) |
| 0 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/server/primitives/` | caution | 727 | 9 | JNI | String offsets and slicing (22); Null references (23) |
| 1 | `server/src/main/kotlin/suwayomi/tachidesk/opds/model/` | ready | 190 | 82 | JNI | Null references (32) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/filter/` | ready | 12 | 98 | JNI | Class inheritance (3) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/global/` | ready | 17 | 98 | JNI | - |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/` | ready | 16 | 98 | JNI | - |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/` | ready | 25 | 98 | JNI | - |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/opds/` | ready | 47 | 97 | JNI | - |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/image/` | ready | 41 | 95 | JNI | Callback-shaped APIs (2); Null references (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/shikimori/dto/` | caution | 92 | 94 | JNI | Null references (2); Division and modulo (1) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/io/` | ready | 56 | 91 | JNI | Class inheritance (5); Null references (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/controller/` | ready | 64 | 90 | JNI | Reflection and prototypes (2); Callback-shaped APIs (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/model/` | ready | 76 | 90 | JNI | Null references (3) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/global/controller/` | ready | 93 | 88 | JNI | Callback-shaped APIs (5); Null references (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/` | ready | 141 | 88 | JNI | Null references (8) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/opds/dto/` | ready | 170 | 88 | JNI | Null references (24) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/dto/` | caution | 268 | 86 | JNI | Null references (12); Exceptions (3) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/bangumi/dto/` | caution | 107 | 86 | JNI | Null references (16); Division and modulo (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangabaka/dto/` | ready | 134 | 86 | JNI | Null references (13); Callback-shaped APIs (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangaupdates/dto/` | caution | 117 | 86 | JNI | Null references (24) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/model/table/columns/` | caution | 63 | 86 | JNI | Null references (5); Class inheritance (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/kitsu/dto/` | caution | 167 | 85 | JNI | Null references (9); Division and modulo (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/opds/util/` | ready | 65 | 83 | JNI | Division and modulo (8); Null references (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/subscriptions/` | ready | 109 | 77 | JNI | Concurrency (8); Callback-shaped APIs (4) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/metadata/` | caution | 235 | 76 | JNI | Null references (26); Integer width and overflow (2) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/loader/` | ready | 100 | 75 | JNI | Callback-shaped APIs (5); Class inheritance (4) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/chapter/` | caution | 202 | 75 | JNI | Null references (10); Callback-shaped APIs (3) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/handlers/` | ready | 755 | 74 | JNI | Callback-shaped APIs (19); Null references (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/github/` | caution | 230 | 74 | JNI | String offsets and slicing (3); Null references (8) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/controller/` | ready | 240 | 72 | JNI | Callback-shaped APIs (7); Null references (6) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/fileProvider/impl/` | ready | 300 | 68 | JNI | Callback-shaped APIs (9); Class inheritance (4) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/model/` | caution | 210 | 68 | JNI | Null references (7); Class inheritance (3) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/model/dataclass/` | caution | 328 | 68 | JNI | Null references (33); Integer width and overflow (5) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/directives/` | ready | 114 | 66 | JNI | Dynamic typing (6); Callback-shaped APIs (3) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/model/table/` | caution | 404 | 66 | JNI | String offsets and slicing (3); Class inheritance (16) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/opds/controller/` | ready | 501 | 66 | JNI | Callback-shaped APIs (32); Null references (26) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/` | blocked | 62 | 60 | JNI | String offsets and slicing (1); Class inheritance (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/source/` | ready | 122 | 52 | JNI | String offsets and slicing (1); Hash iteration order (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/queries/filter/` | caution | 692 | 50 | JNI | Null references (256); Dynamic typing (14) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/source/model/` | blocked | 225 | 49 | JNI | Null references (18); Class inheritance (14) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/global/impl/util/` | blocked | 188 | 46 | JNI | Reflection and prototypes (4); Callback-shaped APIs (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/fileProvider/` | caution | 220 | 46 | JNI | String offsets and slicing (1); Dynamic typing (10) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/source/` | blocked | 108 | 44 | JNI | Class inheritance (2); Concurrency (2) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/source/online/` | caution | 345 | 41 | JNI | Callback-shaped APIs (12); Class inheritance (6) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/` | blocked | 248 | 38 | JNI | Null references (4); Class inheritance (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/opds/repository/` | caution | 1104 | 38 | JNI | Integer width and overflow (45); Callback-shaped APIs (17) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/server/database/` | caution | 376 | 38 | JNI | String offsets and slicing (11); Callback-shaped APIs (8) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangaupdates/` | caution | 362 | 37 | JNI | Hash iteration order (1); Null references (8) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/` | caution | 544 | 36 | JNI | String offsets and slicing (2); Null references (14) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/` | caution | 419 | 33 | JNI | Callback-shaped APIs (23); Dynamic typing (14) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/server/subscriptions/` | caution | 297 | 31 | JNI | Hash iteration order (1); Concurrency (19) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/server/settings/` | caution | 320 | 30 | JNI | String offsets and slicing (2); Hash iteration order (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/server/user/` | caution | 636 | 27 | JNI | String offsets and slicing (2); Null references (11) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/util/` | caution | 333 | 26 | JNI | String offsets and slicing (1); Null references (10) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/shikimori/` | blocked | 418 | 24 | JNI | Hash iteration order (1); Integer width and overflow (11) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/dataLoaders/` | caution | 1226 | 22 | JNI | Callback-shaped APIs (57); Class inheritance (45) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/opds/impl/` | caution | 1484 | 17 | JNI | Integer width and overflow (47); Callback-shaped APIs (19) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/update/` | blocked | 622 | 8 | JNI | Hash iteration order (2); Concurrency (32) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/sync/` | blocked | 503 | 3 | JNI | Hash iteration order (1); Null references (13) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/network/` | blocked | 644 | 0 | JNI | String offsets and slicing (10); Concurrency (11) |
| 5 | `server/src/main/kotlin/eu/kanade/tachiyomi/network/interceptor/` | blocked | 517 | 0 | JNI | Hash iteration order (1); Integer width and overflow (19) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/global/impl/` | caution | 1008 | 0 | JNI | Concurrency (19); Null references (19) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/global/impl/sync/` | blocked | 1432 | 0 | JNI | Hash iteration order (1); Callback-shaped APIs (20) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/mutations/` | blocked | 3938 | 0 | JNI | String offsets and slicing (17); Null references (337) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/queries/` | caution | 2588 | 0 | JNI | String offsets and slicing (4); Null references (376) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/server/` | caution | 536 | 0 | JNI | String offsets and slicing (7); Hash iteration order (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/graphql/types/` | blocked | 2067 | 0 | JNI | Null references (105); Class inheritance (55) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/` | blocked | 2943 | 0 | JNI | String offsets and slicing (7); Callback-shaped APIs (74) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/` | blocked | 534 | 0 | JNI | Hash iteration order (1); Concurrency (15) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/` | blocked | 663 | 0 | JNI | String offsets and slicing (6); Hash iteration order (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/` | blocked | 1099 | 0 | JNI | String offsets and slicing (10); Hash iteration order (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/` | blocked | 686 | 0 | JNI | Hash iteration order (1); Integer width and overflow (31) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/bangumi/` | blocked | 406 | 0 | JNI | Hash iteration order (1); Integer width and overflow (21) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/kitsu/` | blocked | 513 | 0 | JNI | Hash iteration order (1); Integer width and overflow (16) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangabaka/` | blocked | 617 | 0 | JNI | String offsets and slicing (9); Hash iteration order (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/myanimelist/` | blocked | 556 | 0 | JNI | String offsets and slicing (5); Hash iteration order (1) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/` | blocked | 888 | 0 | JNI | String offsets and slicing (2); Hash iteration order (2) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/server/` | blocked | 1051 | 0 | JNI | Callback-shaped APIs (30); Concurrency (18) |
| 5 | `server/src/main/kotlin/suwayomi/tachidesk/server/util/` | blocked | 2050 | 0 | JNI | String offsets and slicing (2); Callback-shaped APIs (46) |
| 6 | `server/src/main/kotlin/suwayomi/tachidesk/` | caution | 9 | 100 | JNI | - |
| 6 | `server/src/main/kotlin/suwayomi/tachidesk/server/database/migration/helpers/` | caution | 54 | 95 | JNI | Class inheritance (1) |
| 7 | `server/src/main/kotlin/suwayomi/tachidesk/server/database/migration/` | caution | 2119 | 30 | JNI | Class inheritance (98); Null references (2) |

### 5. server/server-config (`server/server-config`, portable, 0 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `server/server-config/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/` | ready | 6 | 100 | JNI | - |
| 5 | `server/server-config/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/` | ready | 23 | 97 | JNI | Null references (4); Class inheritance (2) |
| 5 | `server/server-config/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/` | ready | 58 | 91 | JNI | Null references (9); Class inheritance (1) |
| 5 | `server/server-config/src/main/kotlin/suwayomi/tachidesk/graphql/types/` | ready | 159 | 77 | JNI | Null references (13); Class inheritance (2) |
| 5 | `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/util/` | caution | 417 | 35 | JNI | String offsets and slicing (2); Dynamic typing (14) |
| 5 | `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/settings/` | caution | 999 | 15 | JNI | Null references (153); Callback-shaped APIs (25) |
| 5 | `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/` | blocked | 1167 | 0 | JNI | Dynamic typing (14); Concurrency (13) |

### 6. server/server-config-generate (`server/server-config-generate`, portable, 0 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 6 | `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/` | caution | 980 | 34 | JNI | Integer width and overflow (29); Callback-shaped APIs (21) |

## Maven dependencies

| Package | Units | Rust | Fit | Note |
| --- | ---: | --- | --- | --- |
| `android.content` | 22 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.app` | 15 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.net` | 10 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.os` | 6 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.annotation` | 4 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `androidx.preference` | 4 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.text` | 2 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.util` | 2 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.webkit` | 2 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.graphics` | 1 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.print` | 1 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `android.view` | 1 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `io.github` | 47 | ? | unknown |  |
| `uy.kohesive` | 33 | ? | unknown |  |
| `io.javalin` | 23 | ? | unknown |  |
| `suwayomi.tachidesk` | 19 | ? | unknown |  |
| `okhttp3.Response` | 15 | ? | unknown |  |
| `okhttp3.OkHttpClient` | 12 | ? | unknown |  |
| `okhttp3.RequestBody` | 12 | ? | unknown |  |
| `com.expediagroup` | 10 | ? | unknown |  |
| `com.typesafe` | 10 | ? | unknown |  |
| `okhttp3.Headers` | 10 | ? | unknown |  |
| `okhttp3.Interceptor` | 9 | ? | unknown |  |
| `okhttp3.Request` | 8 | ? | unknown |  |
| `org.apache` | 8 | ? | unknown |  |
| `okhttp3.MediaType` | 7 | ? | unknown |  |
| `org.koin` | 7 | ? | unknown |  |
| `graphql.schema` | 6 | ? | unknown |  |
| `nl.adaptivity` | 6 | ? | unknown |  |
| `okhttp3.FormBody` | 6 | ? | unknown |  |
| `okio.buffer` | 6 | ? | unknown |  |
| `rx.Observable` | 5 | ? | unknown |  |
| `graphql.GraphQLContext` | 4 | ? | unknown |  |
| `libcore.net` | 4 | ? | unknown |  |
| `okhttp3.CacheControl` | 4 | ? | unknown |  |
| `okhttp3.HttpUrl` | 4 | ? | unknown |  |
| `org.cef` | 4 | ? | unknown |  |
| `org.jsoup` | 4 | ? | unknown |  |
| `de.neonew` | 3 | ? | unknown |  |
| `graphql.execution` | 3 | ? | unknown |  |
| `net.dongliu` | 3 | ? | unknown |  |
| `okhttp3.Cookie` | 3 | ? | unknown |  |
| `okio.Buffer` | 3 | ? | unknown |  |
| `okio.BufferedSource` | 3 | ? | unknown |  |
| `org.eclipse` | 3 | ? | unknown |  |
| `tools.jackson` | 3 | ? | unknown |  |
| `xyz.nulldev` | 3 | ? | unknown |  |
| `com.android` | 2 | ? | unknown |  |
| `com.github` | 2 | ? | unknown |  |
| `com.googlecode` | 2 | ? | unknown |  |
| `dev.icerock` | 2 | ? | unknown |  |
| `graphql.GraphQL` | 2 | ? | unknown |  |
| `okhttp3.Call` | 2 | ? | unknown |  |
| `okhttp3.Callback` | 2 | ? | unknown |  |
| `okhttp3.ResponseBody` | 2 | ? | unknown |  |
| `okhttp3.internal` | 2 | ? | unknown |  |
| `okio.gzip` | 2 | ? | unknown |  |
| `org.dataloader` | 2 | ? | unknown |  |
| `org.w3c` | 2 | ? | unknown |  |
| `rx.Subscription` | 2 | ? | unknown |  |
| `app.cash` | 1 | ? | unknown |  |
| `at.favre` | 1 | ? | unknown |  |
| `ca.gosyer` | 1 | ? | unknown |  |
| `com.auth0` | 1 | ? | unknown |  |
| `com.cronutils` | 1 | ? | unknown |  |
| `com.jetbrains` | 1 | ? | unknown |  |
| `com.russhwolf` | 1 | ? | unknown |  |
| `com.zaxxer` | 1 | ? | unknown |  |
| `dorkbox.desktop` | 1 | ? | unknown |  |
| `dorkbox.systemTray` | 1 | ? | unknown |  |
| `dorkbox.updates` | 1 | ? | unknown |  |
| `dorkbox.util` | 1 | ? | unknown |  |
| `eu.kanade` | 1 | ? | unknown |  |
| `gg.jte` | 1 | ? | unknown |  |
| `graphql.ExceptionWhileDataFetching` | 1 | ? | unknown |  |
| `graphql.ExecutionResult` | 1 | ? | unknown |  |
| `graphql.introspection` | 1 | ? | unknown |  |
| `graphql.language` | 1 | ? | unknown |  |
| `graphql.scalar` | 1 | ? | unknown |  |
| `it.sauronsoftware` | 1 | ? | unknown |  |
| `jakarta.servlet` | 1 | ? | unknown |  |
| `net.greypanther` | 1 | ? | unknown |  |
| `net.lingala` | 1 | ? | unknown |  |
| `okhttp3.Cache` | 1 | ? | unknown |  |
| `okhttp3.CookieJar` | 1 | ? | unknown |  |
| `okhttp3.MultipartBody` | 1 | ? | unknown |  |
| `okhttp3.logging` | 1 | ? | unknown |  |
| `okio.BufferedSink` | 1 | ? | unknown |  |
| `okio.ForwardingSource` | 1 | ? | unknown |  |
| `okio.GzipSink` | 1 | ? | unknown |  |
| `okio.GzipSource` | 1 | ? | unknown |  |
| `okio.Sink` | 1 | ? | unknown |  |
| `okio.Source` | 1 | ? | unknown |  |
| `okio.sink` | 1 | ? | unknown |  |
| `okio.source` | 1 | ? | unknown |  |
| `okio.withLock` | 1 | ? | unknown |  |
| `org.bouncycastle` | 1 | ? | unknown |  |
| `org.chromium` | 1 | ? | unknown |  |
| `org.h2` | 1 | ? | unknown |  |
| `org.intellij` | 1 | ? | unknown |  |
| `org.objectweb` | 1 | ? | unknown |  |
| `pxb.android` | 1 | ? | unknown |  |
| `rx.Producer` | 1 | ? | unknown |  |
| `rx.Scheduler` | 1 | ? | unknown |  |
| `rx.Subscriber` | 1 | ? | unknown |  |
| `rx.internal` | 1 | ? | unknown |  |
| `kotlinx.coroutines` | 40 | tokio, rayon | partial | suspend functions stay in Kotlin in phase 1 |
| `org.jetbrains.exposed` | 39 | sqlx | partial |  |
| `android.arch.persistence` | 1 | rusqlite | partial | The SQLite access carries; the annotation processor and the DAO it generates do not. |
| `kotlinx.serialization` | 42 | serde, serde_json | good | Kotlinx serialization maps to serde |
| `com.fasterxml.jackson` | 4 | serde_json | good |  |
| `ch.qos.logback` | 2 | tracing | good |  |
| `org.slf4j` | 1 | tracing | good |  |

## Blocked

- `AndroidCompat/src/main/java/android/preference/`: `android.content` has no Rust equivalent.
- `AndroidCompat/src/main/java/androidx/core/net/`: `android.net` has no Rust equivalent.
- `AndroidCompat/src/main/java/kotlinx/coroutines/android/`: `android.os` has no Rust equivalent.
- `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/`: `android.app` has no Rust equivalent.
- `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/info/`: `android.content` has no Rust equivalent.
- `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/io/sharedprefs/`: `android.content` has no Rust equivalent.
- `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/pm/`: `android.content` has no Rust equivalent.
- `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/service/`: `android.app` has no Rust equivalent.
- `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/util/`: `android.net` has no Rust equivalent.
- `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/webkit/`: `android.content` has no Rust equivalent.
- `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/eu/kanade/tachiyomi/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/eu/kanade/tachiyomi/network/`: `android.content` has no Rust equivalent.
- `server/src/main/kotlin/eu/kanade/tachiyomi/network/interceptor/`: `android.os` has no Rust equivalent.
- `server/src/main/kotlin/eu/kanade/tachiyomi/source/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/eu/kanade/tachiyomi/source/model/`: `android.net` has no Rust equivalent.
- `server/src/main/kotlin/eu/kanade/tachiyomi/util/`: `android.util` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/global/impl/sync/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/global/impl/util/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/graphql/mutations/`: `androidx.preference` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/graphql/types/`: `androidx.preference` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/`: `androidx.preference` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/sync/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/`: `android.annotation` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/bangumi/`: `android.annotation` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/kitsu/`: `android.annotation` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangabaka/`: `android.net` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/myanimelist/`: `android.annotation` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/shikimori/`: `android.net` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/update/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/`: `android.content` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/server/`: `android.app` has no Rust equivalent.
- `server/src/main/kotlin/suwayomi/tachidesk/server/util/`: `android.app` has no Rust equivalent.

## Risk guide

- **String offsets and slicing** (High): Rust slices strings at UTF-8 byte offsets that fall on character boundaries. Convert offsets from the source's indexing units as needed and test with non-ASCII text.
- **Regex features the `regex` crate lacks** (High): Lookaround, backreferences and the `y` flag are not in the `regex` crate. Use `fancy-regex` for those patterns, or rewrite them, and test them on non-ASCII text: `\w`, `\b` and case-insensitive matching differ between engines even where a pattern compiles. JS `/i` without `u` never matches a non-ASCII letter to an ASCII one, Rust `(?i)` does (`ſ` matches `s`, the Kelvin sign `K` matches `k`): write `(?i-u)` or compare with `eq_ignore_ascii_case`.
- **Dynamic typing** (Medium): Values whose shape is checked at runtime need an explicit Rust enum or `serde_json::Value`.
- **Exceptions** (Low): Represent source exceptions with `Result`. Preserve the original exception type and message when errors cross the bridge.
- **Class inheritance** (Medium): Class hierarchies become traits plus composition; `instanceof` checks become enums.
- **Reflection and prototypes** (Medium): Proxy, Reflect, Symbol and prototype tricks need a redesign, not a translation.
- **Callback-shaped APIs** (Medium): Function-typed parameters and methods cross the bridge on every call. Keep boundaries coarse: pass data in, get data out.
- **Integer width and overflow** (Medium): Python ints never overflow; C, Go and Java ints wrap or are undefined on overflow. Pick i64, i128 or a bignum crate deliberately, and use wrapping_* where the source wraps.
- **Division and modulo** (Medium): Python `//` and `%` floor toward negative infinity (the remainder takes the sign of the divisor); Rust `/` and `%` truncate. `div_euclid` and `rem_euclid` equal the floor forms only for a positive divisor (`7.div_euclid(-2)` is -3, Python's `7 // -2` is -4): write `q = a / b; if a % b != 0 && (a < 0) != (b < 0) { q - 1 }` and `r = a % b; if r != 0 && (r < 0) != (b < 0) { r + b }`, and record negative divisors. C division by zero is undefined.
- **Hash iteration order** (High): Set and map iteration order comes from the source language's hash function. A port cannot reproduce it: sort before output, or make the order part of the contract.
- **Concurrency** (Medium): Threads, goroutines and locks need a design in Rust (channels, Send/Sync), not a line-by-line translation; keep concurrency in the caller where possible.
- **Null references** (Medium): Any reference may be null in the source: decide per parameter whether it is `Option` and what null means, instead of mapping every value to `Option`.
- **Clock and random numbers** (Low): Results that depend on the time or on random numbers differ on every run, so a plain recording cannot pin them down. Record with `record --pin-clock` (TS/JS with the napi bridge, Python): `Date.now()`, `new Date()` and `Math.random` (`time.time`, `datetime.now` and `random`) then return fixed values during record, diff and gate, and the port reads the same ones from `src/port/pinned.rs` (`now_ms()`, `random()`, a documented mulberry32). Or pass the time and the seed in as parameters.
- **State outside the arguments (globals, environment)** (Medium): A function that reads or changes a module, package or global variable, or reads the environment, does not depend on its arguments alone: a port owns a second copy of the variable (other code of the source module no longer sees its changes) and a recording holds this machine's value. `bridge` keeps such an export in the source language; port it together with the state, or pass the state in as a parameter.
- **Global and app state** (Medium): The result depends on state the running app owns: a singleton reached through a static accessor (`LocaleManager.instance()`, `getInstance()`) or a static field that changes. A port has no such state to read, so `bridge` keeps a function that reads it, directly or through the unit's other functions, in the original. Port the pure part with that state as parameters (the locale, the visitor id) and leave the read in the caller.

## Whole app

Shape: **cli**.

| Entry point | Kind | Found from |
| --- | --- | --- |
| `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/GenerateSettingsMain.kt` | cli | `fun main(` at server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/GenerateSettingsMain.kt:11 |
| `server/src/main/kotlin/suwayomi/tachidesk/Main.kt` | cli | `fun main(` at server/src/main/kotlin/suwayomi/tachidesk/Main.kt:14 |

### Every dependency

| Dependency | Declared | Used by | Rust | Fit | Note |
| --- | --- | --- | --- | --- | --- |
| `android.annotation` (also `android.app`, `android.content`, `android.graphics`, `android.net`, `android.os`, `android.print`, `android.text`, `android.util`, `android.view`, `android.webkit`, `androidx.preference`) | no | 37 | - | none | The Android framework is the platform the port runs under, not a library it replaces. |
| `io.github` | no | 47 | ? | unknown |  |
| `uy.kohesive` | no | 33 | ? | unknown |  |
| `io.javalin` | no | 23 | ? | unknown |  |
| `suwayomi.tachidesk` | no | 19 | ? | unknown |  |
| `okhttp3.Response` | no | 15 | ? | unknown |  |
| `okhttp3.OkHttpClient` | no | 12 | ? | unknown |  |
| `okhttp3.RequestBody` | no | 12 | ? | unknown |  |
| `com.expediagroup` | no | 10 | ? | unknown |  |
| `com.typesafe` | no | 10 | ? | unknown |  |
| `okhttp3.Headers` | no | 10 | ? | unknown |  |
| `okhttp3.Interceptor` | no | 9 | ? | unknown |  |
| `okhttp3.Request` | no | 8 | ? | unknown |  |
| `org.apache` | no | 8 | ? | unknown |  |
| `okhttp3.MediaType` | no | 7 | ? | unknown |  |
| `org.koin` | no | 7 | ? | unknown |  |
| `graphql.schema` | no | 6 | ? | unknown |  |
| `nl.adaptivity` | no | 6 | ? | unknown |  |
| `okhttp3.FormBody` | no | 6 | ? | unknown |  |
| `okio.buffer` | no | 6 | ? | unknown |  |
| `rx.Observable` | no | 5 | ? | unknown |  |
| `graphql.GraphQLContext` | no | 4 | ? | unknown |  |
| `libcore.net` | no | 4 | ? | unknown |  |
| `okhttp3.CacheControl` | no | 4 | ? | unknown |  |
| `okhttp3.HttpUrl` | no | 4 | ? | unknown |  |
| `org.cef` | no | 4 | ? | unknown |  |
| `org.jsoup` | no | 4 | ? | unknown |  |
| `de.neonew` | no | 3 | ? | unknown |  |
| `graphql.execution` | no | 3 | ? | unknown |  |
| `net.dongliu` | no | 3 | ? | unknown |  |
| `okhttp3.Cookie` | no | 3 | ? | unknown |  |
| `okio.Buffer` | no | 3 | ? | unknown |  |
| `okio.BufferedSource` | no | 3 | ? | unknown |  |
| `org.eclipse` | no | 3 | ? | unknown |  |
| `tools.jackson` | no | 3 | ? | unknown |  |
| `xyz.nulldev` | no | 3 | ? | unknown |  |
| `com.android` | no | 2 | ? | unknown |  |
| `com.github` | no | 2 | ? | unknown |  |
| `com.googlecode` | no | 2 | ? | unknown |  |
| `dev.icerock` | no | 2 | ? | unknown |  |
| `graphql.GraphQL` | no | 2 | ? | unknown |  |
| `okhttp3.Call` | no | 2 | ? | unknown |  |
| `okhttp3.Callback` | no | 2 | ? | unknown |  |
| `okhttp3.ResponseBody` | no | 2 | ? | unknown |  |
| `okhttp3.internal` | no | 2 | ? | unknown |  |
| `okio.gzip` | no | 2 | ? | unknown |  |
| `org.dataloader` | no | 2 | ? | unknown |  |
| `org.w3c` | no | 2 | ? | unknown |  |
| `rx.Subscription` | no | 2 | ? | unknown |  |
| `app.cash` | no | 1 | ? | unknown |  |
| `at.favre` | no | 1 | ? | unknown |  |
| `ca.gosyer` | no | 1 | ? | unknown |  |
| `com.auth0` | no | 1 | ? | unknown |  |
| `com.cronutils` | no | 1 | ? | unknown |  |
| `com.jetbrains` | no | 1 | ? | unknown |  |
| `com.russhwolf` | no | 1 | ? | unknown |  |
| `com.zaxxer` | no | 1 | ? | unknown |  |
| `dorkbox.desktop` | no | 1 | ? | unknown |  |
| `dorkbox.systemTray` | no | 1 | ? | unknown |  |
| `dorkbox.updates` | no | 1 | ? | unknown |  |
| `dorkbox.util` | no | 1 | ? | unknown |  |
| `eu.kanade` | no | 1 | ? | unknown |  |
| `gg.jte` | no | 1 | ? | unknown |  |
| `graphql.ExceptionWhileDataFetching` | no | 1 | ? | unknown |  |
| `graphql.ExecutionResult` | no | 1 | ? | unknown |  |
| `graphql.introspection` | no | 1 | ? | unknown |  |
| `graphql.language` | no | 1 | ? | unknown |  |
| `graphql.scalar` | no | 1 | ? | unknown |  |
| `it.sauronsoftware` | no | 1 | ? | unknown |  |
| `jakarta.servlet` | no | 1 | ? | unknown |  |
| `net.greypanther` | no | 1 | ? | unknown |  |
| `net.lingala` | no | 1 | ? | unknown |  |
| `okhttp3.Cache` | no | 1 | ? | unknown |  |
| `okhttp3.CookieJar` | no | 1 | ? | unknown |  |
| `okhttp3.MultipartBody` | no | 1 | ? | unknown |  |
| `okhttp3.logging` | no | 1 | ? | unknown |  |
| `okio.BufferedSink` | no | 1 | ? | unknown |  |
| `okio.ForwardingSource` | no | 1 | ? | unknown |  |
| `okio.GzipSink` | no | 1 | ? | unknown |  |
| `okio.GzipSource` | no | 1 | ? | unknown |  |
| `okio.Sink` | no | 1 | ? | unknown |  |
| `okio.Source` | no | 1 | ? | unknown |  |
| `okio.sink` | no | 1 | ? | unknown |  |
| `okio.source` | no | 1 | ? | unknown |  |
| `okio.withLock` | no | 1 | ? | unknown |  |
| `org.bouncycastle` | no | 1 | ? | unknown |  |
| `org.chromium` | no | 1 | ? | unknown |  |
| `org.h2` | no | 1 | ? | unknown |  |
| `org.intellij` | no | 1 | ? | unknown |  |
| `org.objectweb` | no | 1 | ? | unknown |  |
| `pxb.android` | no | 1 | ? | unknown |  |
| `rx.Producer` | no | 1 | ? | unknown |  |
| `rx.Scheduler` | no | 1 | ? | unknown |  |
| `rx.Subscriber` | no | 1 | ? | unknown |  |
| `rx.internal` | no | 1 | ? | unknown |  |
| `kotlinx.coroutines` | no | 40 | tokio, rayon | partial | suspend functions stay in Kotlin in phase 1 |
| `org.jetbrains.exposed` | no | 39 | sqlx | partial |  |
| `android.arch.persistence` | no | 1 | rusqlite | partial | The SQLite access carries; the annotation processor and the DAO it generates do not. |
| `kotlinx.serialization` | no | 42 | serde, serde_json | good | Kotlinx serialization maps to serde |
| `com.fasterxml.jackson` | no | 4 | serde_json | good |  |
| `ch.qos.logback` (also `org.slf4j`) | no | 2 | tracing | good |  |

### Pieces, in port order

- wave 0: `AndroidCompat/Config/src/main/java/xyz/nulldev/ts/config/` (315 lines)
- wave 0: `AndroidCompat/Config/src/main/java/xyz/nulldev/ts/config/util/` (5 lines)
- wave 0: `AndroidCompat/src/main/java/android/preference/` (12 lines)
- wave 0: `AndroidCompat/src/main/java/androidx/core/net/` (10 lines)
- wave 0: `AndroidCompat/src/main/java/io/requery/android/database/sqlite/` (6 lines)
- wave 0: `AndroidCompat/src/main/java/kotlinx/coroutines/android/` (109 lines)
- wave 0: `AndroidCompat/src/main/java/rx.android.schedulers/` (12 lines)
- wave 0: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/db/` (836 lines)
- wave 0: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/res/` (19 lines)
- wave 0: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/service/` (52 lines)
- wave 0: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/util/` (73 lines)
- wave 0: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/webkit/` (2209 lines)
- wave 0: `buildSrc/src/main/kotlin/Constants.kt` (21 lines)
- wave 0: `server/server-config/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/` (6 lines)
- wave 0: `server/src/main/kotlin/eu/kanade/tachiyomi/util/` (26 lines)
- wave 0: `server/src/main/kotlin/eu/kanade/tachiyomi/util/chapter/` (115 lines)
- wave 0: `server/src/main/kotlin/eu/kanade/tachiyomi/util/lang/` (106 lines)
- wave 0: `server/src/main/kotlin/eu/kanade/tachiyomi/util/storage/` (106 lines)
- wave 0: `server/src/main/kotlin/suwayomi/tachidesk/global/model/table/` (75 lines)
- wave 0: `server/src/main/kotlin/suwayomi/tachidesk/graphql/server/primitives/` (727 lines)
- wave 0: `server/src/main/kotlin/suwayomi/tachidesk/i18n/` (38 lines)
- wave 0: `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/myanimelist/dto/` (107 lines)
- wave 0: `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/lang/` (57 lines)
- wave 0: `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/network/` (84 lines)
- wave 0: `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/storage/` (371 lines)
- wave 0: `server/src/main/kotlin/suwayomi/tachidesk/opds/constants/` (31 lines)
- wave 0: `server/src/main/kotlin/suwayomi/tachidesk/server/database/trigger/` (194 lines)
- wave 1: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/config/` (57 lines)
- wave 1: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/io/sharedprefs/` (318 lines)
- wave 1: `server/src/main/kotlin/suwayomi/tachidesk/opds/model/` (190 lines)
- wave 2: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/info/` (14 lines)
- wave 2: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/io/` (30 lines)
- wave 3: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/pm/` (197 lines)
- wave 4: `AndroidCompat/src/main/java/xyz/nulldev/androidcompat/` (56 lines)
- wave 5: `server/server-config/src/main/kotlin/suwayomi/tachidesk/graphql/types/`, `server/server-config/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/`, `server/server-config/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/`, `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/`, `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/settings/`, `server/server-config/src/main/kotlin/suwayomi/tachidesk/server/util/`, `server/src/main/kotlin/eu/kanade/tachiyomi/`, `server/src/main/kotlin/eu/kanade/tachiyomi/network/`, `server/src/main/kotlin/eu/kanade/tachiyomi/network/interceptor/`, `server/src/main/kotlin/eu/kanade/tachiyomi/source/`, `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/`, `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/filter/`, `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/image/`, `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/io/`, `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/loader/`, `server/src/main/kotlin/eu/kanade/tachiyomi/source/local/metadata/`, `server/src/main/kotlin/eu/kanade/tachiyomi/source/model/`, `server/src/main/kotlin/eu/kanade/tachiyomi/source/online/`, `server/src/main/kotlin/suwayomi/tachidesk/global/`, `server/src/main/kotlin/suwayomi/tachidesk/global/controller/`, `server/src/main/kotlin/suwayomi/tachidesk/global/impl/`, `server/src/main/kotlin/suwayomi/tachidesk/global/impl/sync/`, `server/src/main/kotlin/suwayomi/tachidesk/global/impl/util/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/controller/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/dataLoaders/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/directives/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/mutations/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/queries/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/queries/filter/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/server/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/server/subscriptions/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/subscriptions/`, `server/src/main/kotlin/suwayomi/tachidesk/graphql/types/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/controller/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/handlers/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/chapter/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/fileProvider/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/fileProvider/impl/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/model/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/github/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/sync/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/dto/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/bangumi/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/bangumi/dto/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/kitsu/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/kitsu/dto/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangabaka/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangabaka/dto/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangaupdates/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangaupdates/dto/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/model/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/myanimelist/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/shikimori/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/shikimori/dto/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/update/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/source/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/model/dataclass/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/model/table/`, `server/src/main/kotlin/suwayomi/tachidesk/manga/model/table/columns/`, `server/src/main/kotlin/suwayomi/tachidesk/opds/`, `server/src/main/kotlin/suwayomi/tachidesk/opds/controller/`, `server/src/main/kotlin/suwayomi/tachidesk/opds/dto/`, `server/src/main/kotlin/suwayomi/tachidesk/opds/impl/`, `server/src/main/kotlin/suwayomi/tachidesk/opds/repository/`, `server/src/main/kotlin/suwayomi/tachidesk/opds/util/`, `server/src/main/kotlin/suwayomi/tachidesk/server/`, `server/src/main/kotlin/suwayomi/tachidesk/server/database/`, `server/src/main/kotlin/suwayomi/tachidesk/server/settings/`, `server/src/main/kotlin/suwayomi/tachidesk/server/user/`, `server/src/main/kotlin/suwayomi/tachidesk/server/util/`, `server/src/main/kotlin/suwayomi/tachidesk/util/`, tangled: one piece (43912 lines)
- wave 6: `server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/` (980 lines)
- wave 6: `server/src/main/kotlin/suwayomi/tachidesk/` (9 lines)
- wave 6: `server/src/main/kotlin/suwayomi/tachidesk/server/database/migration/helpers/` (54 lines)
- wave 7: `server/src/main/kotlin/suwayomi/tachidesk/server/database/migration/` (2119 lines)

### Decisions for the user

**D1** (shape): The app is a cli, entered through server/server-config-generate/src/main/kotlin/suwayomi/tachidesk/server/settings/generation/GenerateSettingsMain.kt, server/src/main/kotlin/suwayomi/tachidesk/Main.kt. Port every entry point, in that shape?

> Yes: a clap front door (`app front-door`) takes every command over first

**D2** (blocked AndroidCompat/src/main/java/android/preference/): AndroidCompat/src/main/java/android/preference/ is blocked: `android.content` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D3** (blocked AndroidCompat/src/main/java/androidx/core/net/): AndroidCompat/src/main/java/androidx/core/net/ is blocked: `android.net` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D4** (blocked AndroidCompat/src/main/java/kotlinx/coroutines/android/): AndroidCompat/src/main/java/kotlinx/coroutines/android/ is blocked: `android.os` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D5** (blocked AndroidCompat/src/main/java/xyz/nulldev/androidcompat/): AndroidCompat/src/main/java/xyz/nulldev/androidcompat/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D6** (blocked AndroidCompat/src/main/java/xyz/nulldev/androidcompat/info/): AndroidCompat/src/main/java/xyz/nulldev/androidcompat/info/ is blocked: `android.content` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D7** (blocked AndroidCompat/src/main/java/xyz/nulldev/androidcompat/io/sharedprefs/): AndroidCompat/src/main/java/xyz/nulldev/androidcompat/io/sharedprefs/ is blocked: `android.content` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D8** (blocked AndroidCompat/src/main/java/xyz/nulldev/androidcompat/pm/): AndroidCompat/src/main/java/xyz/nulldev/androidcompat/pm/ is blocked: `android.content` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D9** (blocked AndroidCompat/src/main/java/xyz/nulldev/androidcompat/service/): AndroidCompat/src/main/java/xyz/nulldev/androidcompat/service/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D10** (blocked AndroidCompat/src/main/java/xyz/nulldev/androidcompat/util/): AndroidCompat/src/main/java/xyz/nulldev/androidcompat/util/ is blocked: `android.net` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D11** (blocked AndroidCompat/src/main/java/xyz/nulldev/androidcompat/webkit/): AndroidCompat/src/main/java/xyz/nulldev/androidcompat/webkit/ is blocked: `android.content` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D12** (blocked server/server-config/src/main/kotlin/suwayomi/tachidesk/server/): server/server-config/src/main/kotlin/suwayomi/tachidesk/server/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D13** (blocked server/src/main/kotlin/eu/kanade/tachiyomi/): server/src/main/kotlin/eu/kanade/tachiyomi/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D14** (blocked server/src/main/kotlin/eu/kanade/tachiyomi/network/): server/src/main/kotlin/eu/kanade/tachiyomi/network/ is blocked: `android.content` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D15** (blocked server/src/main/kotlin/eu/kanade/tachiyomi/network/interceptor/): server/src/main/kotlin/eu/kanade/tachiyomi/network/interceptor/ is blocked: `android.os` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D16** (blocked server/src/main/kotlin/eu/kanade/tachiyomi/source/): server/src/main/kotlin/eu/kanade/tachiyomi/source/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D17** (blocked server/src/main/kotlin/eu/kanade/tachiyomi/source/model/): server/src/main/kotlin/eu/kanade/tachiyomi/source/model/ is blocked: `android.net` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D18** (blocked server/src/main/kotlin/eu/kanade/tachiyomi/util/): server/src/main/kotlin/eu/kanade/tachiyomi/util/ is blocked: `android.util` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D19** (blocked server/src/main/kotlin/suwayomi/tachidesk/global/impl/sync/): server/src/main/kotlin/suwayomi/tachidesk/global/impl/sync/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D20** (blocked server/src/main/kotlin/suwayomi/tachidesk/global/impl/util/): server/src/main/kotlin/suwayomi/tachidesk/global/impl/util/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D21** (blocked server/src/main/kotlin/suwayomi/tachidesk/graphql/mutations/): server/src/main/kotlin/suwayomi/tachidesk/graphql/mutations/ is blocked: `androidx.preference` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D22** (blocked server/src/main/kotlin/suwayomi/tachidesk/graphql/types/): server/src/main/kotlin/suwayomi/tachidesk/graphql/types/ is blocked: `androidx.preference` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D23** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/ is blocked: `androidx.preference` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D24** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D25** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D26** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D27** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/sync/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/sync/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D28** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D29** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/ is blocked: `android.annotation` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D30** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/bangumi/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/bangumi/ is blocked: `android.annotation` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D31** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/kitsu/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/kitsu/ is blocked: `android.annotation` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D32** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangabaka/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangabaka/ is blocked: `android.net` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D33** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/myanimelist/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/myanimelist/ is blocked: `android.annotation` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D34** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/shikimori/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/shikimori/ is blocked: `android.net` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D35** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/update/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/update/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D36** (blocked server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/): server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/ is blocked: `android.content` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D37** (blocked server/src/main/kotlin/suwayomi/tachidesk/server/): server/src/main/kotlin/suwayomi/tachidesk/server/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D38** (blocked server/src/main/kotlin/suwayomi/tachidesk/server/util/): server/src/main/kotlin/suwayomi/tachidesk/server/util/ is blocked: `android.app` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D39** (dependency android.annotation): No crate does what android.annotation does (used by 37 units; The Android framework is the platform the port runs under, not a library it replaces). Reimplement what the app uses, or drop the feature?

> Reimplement only the part the app uses, proved by its recorded cases

**D40** (dependency io.github): Which crate replaces io.github (used by 47 units)?

> Research it against primary sources into rust/research/io.github.md before porting what uses it

**D41** (dependency uy.kohesive): Which crate replaces uy.kohesive (used by 33 units)?

> Research it against primary sources into rust/research/uy.kohesive.md before porting what uses it

**D42** (dependency io.javalin): Which crate replaces io.javalin (used by 23 units)?

> Research it against primary sources into rust/research/io.javalin.md before porting what uses it

**D43** (dependency suwayomi.tachidesk): Which crate replaces suwayomi.tachidesk (used by 19 units)?

> Research it against primary sources into rust/research/suwayomi.tachidesk.md before porting what uses it

**D44** (dependency okhttp3.Response): Which crate replaces okhttp3.Response (used by 15 units)?

> Research it against primary sources into rust/research/okhttp3.Response.md before porting what uses it

**D45** (dependency okhttp3.OkHttpClient): Which crate replaces okhttp3.OkHttpClient (used by 12 units)?

> Research it against primary sources into rust/research/okhttp3.OkHttpClient.md before porting what uses it

**D46** (dependency okhttp3.RequestBody): Which crate replaces okhttp3.RequestBody (used by 12 units)?

> Research it against primary sources into rust/research/okhttp3.RequestBody.md before porting what uses it

**D47** (dependency com.expediagroup): Which crate replaces com.expediagroup (used by 10 units)?

> Research it against primary sources into rust/research/com.expediagroup.md before porting what uses it

**D48** (dependency com.typesafe): Which crate replaces com.typesafe (used by 10 units)?

> Research it against primary sources into rust/research/com.typesafe.md before porting what uses it

**D49** (dependency okhttp3.Headers): Which crate replaces okhttp3.Headers (used by 10 units)?

> Research it against primary sources into rust/research/okhttp3.Headers.md before porting what uses it

**D50** (dependency okhttp3.Interceptor): Which crate replaces okhttp3.Interceptor (used by 9 units)?

> Research it against primary sources into rust/research/okhttp3.Interceptor.md before porting what uses it

**D51** (dependency okhttp3.Request): Which crate replaces okhttp3.Request (used by 8 units)?

> Research it against primary sources into rust/research/okhttp3.Request.md before porting what uses it

**D52** (dependency org.apache): Which crate replaces org.apache (used by 8 units)?

> Research it against primary sources into rust/research/org.apache.md before porting what uses it

**D53** (dependency okhttp3.MediaType): Which crate replaces okhttp3.MediaType (used by 7 units)?

> Research it against primary sources into rust/research/okhttp3.MediaType.md before porting what uses it

**D54** (dependency org.koin): Which crate replaces org.koin (used by 7 units)?

> Research it against primary sources into rust/research/org.koin.md before porting what uses it

**D55** (dependency graphql.schema): Which crate replaces graphql.schema (used by 6 units)?

> Research it against primary sources into rust/research/graphql.schema.md before porting what uses it

**D56** (dependency nl.adaptivity): Which crate replaces nl.adaptivity (used by 6 units)?

> Research it against primary sources into rust/research/nl.adaptivity.md before porting what uses it

**D57** (dependency okhttp3.FormBody): Which crate replaces okhttp3.FormBody (used by 6 units)?

> Research it against primary sources into rust/research/okhttp3.FormBody.md before porting what uses it

**D58** (dependency okio.buffer): Which crate replaces okio.buffer (used by 6 units)?

> Research it against primary sources into rust/research/okio.buffer.md before porting what uses it

**D59** (dependency rx.Observable): Which crate replaces rx.Observable (used by 5 units)?

> Research it against primary sources into rust/research/rx.Observable.md before porting what uses it

**D60** (dependency graphql.GraphQLContext): Which crate replaces graphql.GraphQLContext (used by 4 units)?

> Research it against primary sources into rust/research/graphql.GraphQLContext.md before porting what uses it

**D61** (dependency libcore.net): Which crate replaces libcore.net (used by 4 units)?

> Research it against primary sources into rust/research/libcore.net.md before porting what uses it

**D62** (dependency okhttp3.CacheControl): Which crate replaces okhttp3.CacheControl (used by 4 units)?

> Research it against primary sources into rust/research/okhttp3.CacheControl.md before porting what uses it

**D63** (dependency okhttp3.HttpUrl): Which crate replaces okhttp3.HttpUrl (used by 4 units)?

> Research it against primary sources into rust/research/okhttp3.HttpUrl.md before porting what uses it

**D64** (dependency org.cef): Which crate replaces org.cef (used by 4 units)?

> Research it against primary sources into rust/research/org.cef.md before porting what uses it

**D65** (dependency org.jsoup): Which crate replaces org.jsoup (used by 4 units)?

> Research it against primary sources into rust/research/org.jsoup.md before porting what uses it

**D66** (dependency de.neonew): Which crate replaces de.neonew (used by 3 units)?

> Research it against primary sources into rust/research/de.neonew.md before porting what uses it

**D67** (dependency graphql.execution): Which crate replaces graphql.execution (used by 3 units)?

> Research it against primary sources into rust/research/graphql.execution.md before porting what uses it

**D68** (dependency net.dongliu): Which crate replaces net.dongliu (used by 3 units)?

> Research it against primary sources into rust/research/net.dongliu.md before porting what uses it

**D69** (dependency okhttp3.Cookie): Which crate replaces okhttp3.Cookie (used by 3 units)?

> Research it against primary sources into rust/research/okhttp3.Cookie.md before porting what uses it

**D70** (dependency okio.Buffer): Which crate replaces okio.Buffer (used by 3 units)?

> Research it against primary sources into rust/research/okio.Buffer.md before porting what uses it

**D71** (dependency okio.BufferedSource): Which crate replaces okio.BufferedSource (used by 3 units)?

> Research it against primary sources into rust/research/okio.BufferedSource.md before porting what uses it

**D72** (dependency org.eclipse): Which crate replaces org.eclipse (used by 3 units)?

> Research it against primary sources into rust/research/org.eclipse.md before porting what uses it

**D73** (dependency tools.jackson): Which crate replaces tools.jackson (used by 3 units)?

> Research it against primary sources into rust/research/tools.jackson.md before porting what uses it

**D74** (dependency xyz.nulldev): Which crate replaces xyz.nulldev (used by 3 units)?

> Research it against primary sources into rust/research/xyz.nulldev.md before porting what uses it

**D75** (dependency com.android): Which crate replaces com.android (used by 2 units)?

> Research it against primary sources into rust/research/com.android.md before porting what uses it

**D76** (dependency com.github): Which crate replaces com.github (used by 2 units)?

> Research it against primary sources into rust/research/com.github.md before porting what uses it

**D77** (dependency com.googlecode): Which crate replaces com.googlecode (used by 2 units)?

> Research it against primary sources into rust/research/com.googlecode.md before porting what uses it

**D78** (dependency dev.icerock): Which crate replaces dev.icerock (used by 2 units)?

> Research it against primary sources into rust/research/dev.icerock.md before porting what uses it

**D79** (dependency graphql.GraphQL): Which crate replaces graphql.GraphQL (used by 2 units)?

> Research it against primary sources into rust/research/graphql.GraphQL.md before porting what uses it

**D80** (dependency okhttp3.Call): Which crate replaces okhttp3.Call (used by 2 units)?

> Research it against primary sources into rust/research/okhttp3.Call.md before porting what uses it

**D81** (dependency okhttp3.Callback): Which crate replaces okhttp3.Callback (used by 2 units)?

> Research it against primary sources into rust/research/okhttp3.Callback.md before porting what uses it

**D82** (dependency okhttp3.ResponseBody): Which crate replaces okhttp3.ResponseBody (used by 2 units)?

> Research it against primary sources into rust/research/okhttp3.ResponseBody.md before porting what uses it

**D83** (dependency okhttp3.internal): Which crate replaces okhttp3.internal (used by 2 units)?

> Research it against primary sources into rust/research/okhttp3.internal.md before porting what uses it

**D84** (dependency okio.gzip): Which crate replaces okio.gzip (used by 2 units)?

> Research it against primary sources into rust/research/okio.gzip.md before porting what uses it

**D85** (dependency org.dataloader): Which crate replaces org.dataloader (used by 2 units)?

> Research it against primary sources into rust/research/org.dataloader.md before porting what uses it

**D86** (dependency org.w3c): Which crate replaces org.w3c (used by 2 units)?

> Research it against primary sources into rust/research/org.w3c.md before porting what uses it

**D87** (dependency rx.Subscription): Which crate replaces rx.Subscription (used by 2 units)?

> Research it against primary sources into rust/research/rx.Subscription.md before porting what uses it

**D88** (dependency app.cash): Which crate replaces app.cash (used by 1 unit)?

> Research it against primary sources into rust/research/app.cash.md before porting what uses it

**D89** (dependency at.favre): Which crate replaces at.favre (used by 1 unit)?

> Research it against primary sources into rust/research/at.favre.md before porting what uses it

**D90** (dependency ca.gosyer): Which crate replaces ca.gosyer (used by 1 unit)?

> Research it against primary sources into rust/research/ca.gosyer.md before porting what uses it

**D91** (dependency com.auth0): Which crate replaces com.auth0 (used by 1 unit)?

> Research it against primary sources into rust/research/com.auth0.md before porting what uses it

**D92** (dependency com.cronutils): Which crate replaces com.cronutils (used by 1 unit)?

> Research it against primary sources into rust/research/com.cronutils.md before porting what uses it

**D93** (dependency com.jetbrains): Which crate replaces com.jetbrains (used by 1 unit)?

> Research it against primary sources into rust/research/com.jetbrains.md before porting what uses it

**D94** (dependency com.russhwolf): Which crate replaces com.russhwolf (used by 1 unit)?

> Research it against primary sources into rust/research/com.russhwolf.md before porting what uses it

**D95** (dependency com.zaxxer): Which crate replaces com.zaxxer (used by 1 unit)?

> Research it against primary sources into rust/research/com.zaxxer.md before porting what uses it

**D96** (dependency dorkbox.desktop): Which crate replaces dorkbox.desktop (used by 1 unit)?

> Research it against primary sources into rust/research/dorkbox.desktop.md before porting what uses it

**D97** (dependency dorkbox.systemTray): Which crate replaces dorkbox.systemTray (used by 1 unit)?

> Research it against primary sources into rust/research/dorkbox.systemTray.md before porting what uses it

**D98** (dependency dorkbox.updates): Which crate replaces dorkbox.updates (used by 1 unit)?

> Research it against primary sources into rust/research/dorkbox.updates.md before porting what uses it

**D99** (dependency dorkbox.util): Which crate replaces dorkbox.util (used by 1 unit)?

> Research it against primary sources into rust/research/dorkbox.util.md before porting what uses it

**D100** (dependency eu.kanade): Which crate replaces eu.kanade (used by 1 unit)?

> Research it against primary sources into rust/research/eu.kanade.md before porting what uses it

**D101** (dependency gg.jte): Which crate replaces gg.jte (used by 1 unit)?

> Research it against primary sources into rust/research/gg.jte.md before porting what uses it

**D102** (dependency graphql.ExceptionWhileDataFetching): Which crate replaces graphql.ExceptionWhileDataFetching (used by 1 unit)?

> Research it against primary sources into rust/research/graphql.ExceptionWhileDataFetching.md before porting what uses it

**D103** (dependency graphql.ExecutionResult): Which crate replaces graphql.ExecutionResult (used by 1 unit)?

> Research it against primary sources into rust/research/graphql.ExecutionResult.md before porting what uses it

**D104** (dependency graphql.introspection): Which crate replaces graphql.introspection (used by 1 unit)?

> Research it against primary sources into rust/research/graphql.introspection.md before porting what uses it

**D105** (dependency graphql.language): Which crate replaces graphql.language (used by 1 unit)?

> Research it against primary sources into rust/research/graphql.language.md before porting what uses it

**D106** (dependency graphql.scalar): Which crate replaces graphql.scalar (used by 1 unit)?

> Research it against primary sources into rust/research/graphql.scalar.md before porting what uses it

**D107** (dependency it.sauronsoftware): Which crate replaces it.sauronsoftware (used by 1 unit)?

> Research it against primary sources into rust/research/it.sauronsoftware.md before porting what uses it

**D108** (dependency jakarta.servlet): Which crate replaces jakarta.servlet (used by 1 unit)?

> Research it against primary sources into rust/research/jakarta.servlet.md before porting what uses it

**D109** (dependency net.greypanther): Which crate replaces net.greypanther (used by 1 unit)?

> Research it against primary sources into rust/research/net.greypanther.md before porting what uses it

**D110** (dependency net.lingala): Which crate replaces net.lingala (used by 1 unit)?

> Research it against primary sources into rust/research/net.lingala.md before porting what uses it

**D111** (dependency okhttp3.Cache): Which crate replaces okhttp3.Cache (used by 1 unit)?

> Research it against primary sources into rust/research/okhttp3.Cache.md before porting what uses it

**D112** (dependency okhttp3.CookieJar): Which crate replaces okhttp3.CookieJar (used by 1 unit)?

> Research it against primary sources into rust/research/okhttp3.CookieJar.md before porting what uses it

**D113** (dependency okhttp3.MultipartBody): Which crate replaces okhttp3.MultipartBody (used by 1 unit)?

> Research it against primary sources into rust/research/okhttp3.MultipartBody.md before porting what uses it

**D114** (dependency okhttp3.logging): Which crate replaces okhttp3.logging (used by 1 unit)?

> Research it against primary sources into rust/research/okhttp3.logging.md before porting what uses it

**D115** (dependency okio.BufferedSink): Which crate replaces okio.BufferedSink (used by 1 unit)?

> Research it against primary sources into rust/research/okio.BufferedSink.md before porting what uses it

**D116** (dependency okio.ForwardingSource): Which crate replaces okio.ForwardingSource (used by 1 unit)?

> Research it against primary sources into rust/research/okio.ForwardingSource.md before porting what uses it

**D117** (dependency okio.GzipSink): Which crate replaces okio.GzipSink (used by 1 unit)?

> Research it against primary sources into rust/research/okio.GzipSink.md before porting what uses it

**D118** (dependency okio.GzipSource): Which crate replaces okio.GzipSource (used by 1 unit)?

> Research it against primary sources into rust/research/okio.GzipSource.md before porting what uses it

**D119** (dependency okio.Sink): Which crate replaces okio.Sink (used by 1 unit)?

> Research it against primary sources into rust/research/okio.Sink.md before porting what uses it

**D120** (dependency okio.Source): Which crate replaces okio.Source (used by 1 unit)?

> Research it against primary sources into rust/research/okio.Source.md before porting what uses it

**D121** (dependency okio.sink): Which crate replaces okio.sink (used by 1 unit)?

> Research it against primary sources into rust/research/okio.sink.md before porting what uses it

**D122** (dependency okio.source): Which crate replaces okio.source (used by 1 unit)?

> Research it against primary sources into rust/research/okio.source.md before porting what uses it

**D123** (dependency okio.withLock): Which crate replaces okio.withLock (used by 1 unit)?

> Research it against primary sources into rust/research/okio.withLock.md before porting what uses it

**D124** (dependency org.bouncycastle): Which crate replaces org.bouncycastle (used by 1 unit)?

> Research it against primary sources into rust/research/org.bouncycastle.md before porting what uses it

**D125** (dependency org.chromium): Which crate replaces org.chromium (used by 1 unit)?

> Research it against primary sources into rust/research/org.chromium.md before porting what uses it

**D126** (dependency org.h2): Which crate replaces org.h2 (used by 1 unit)?

> Research it against primary sources into rust/research/org.h2.md before porting what uses it

**D127** (dependency org.intellij): Which crate replaces org.intellij (used by 1 unit)?

> Research it against primary sources into rust/research/org.intellij.md before porting what uses it

**D128** (dependency org.objectweb): Which crate replaces org.objectweb (used by 1 unit)?

> Research it against primary sources into rust/research/org.objectweb.md before porting what uses it

**D129** (dependency pxb.android): Which crate replaces pxb.android (used by 1 unit)?

> Research it against primary sources into rust/research/pxb.android.md before porting what uses it

**D130** (dependency rx.Producer): Which crate replaces rx.Producer (used by 1 unit)?

> Research it against primary sources into rust/research/rx.Producer.md before porting what uses it

**D131** (dependency rx.Scheduler): Which crate replaces rx.Scheduler (used by 1 unit)?

> Research it against primary sources into rust/research/rx.Scheduler.md before porting what uses it

**D132** (dependency rx.Subscriber): Which crate replaces rx.Subscriber (used by 1 unit)?

> Research it against primary sources into rust/research/rx.Subscriber.md before porting what uses it

**D133** (dependency rx.internal): Which crate replaces rx.internal (used by 1 unit)?

> Research it against primary sources into rust/research/rx.internal.md before porting what uses it

**D134** (dependency kotlinx.coroutines): kotlinx.coroutines maps to tokio, rayon only in part (used by 40 units; suspend functions stay in Kotlin in phase 1). Use it?

> Use tokio, rayon, and record cases for the behavior it does not cover

**D135** (dependency org.jetbrains.exposed): org.jetbrains.exposed maps to sqlx only in part (used by 39 units). Use it?

> Use sqlx, and record cases for the behavior it does not cover

**D136** (dependency android.arch.persistence): android.arch.persistence maps to rusqlite only in part (used by 1 unit; The SQLite access carries; the annotation processor and the DAO it generates do not). Use it?

> Use rusqlite, and record cases for the behavior it does not cover

**D137** (tangled units): server/server-config/src/main/kotlin/suwayomi/tachidesk/graphql/types/, server/server-config/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/, server/server-config/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/, server/server-config/src/main/kotlin/suwayomi/tachidesk/server/, server/server-config/src/main/kotlin/suwayomi/tachidesk/server/settings/, server/server-config/src/main/kotlin/suwayomi/tachidesk/server/util/, server/src/main/kotlin/eu/kanade/tachiyomi/, server/src/main/kotlin/eu/kanade/tachiyomi/network/, server/src/main/kotlin/eu/kanade/tachiyomi/network/interceptor/, server/src/main/kotlin/eu/kanade/tachiyomi/source/, server/src/main/kotlin/eu/kanade/tachiyomi/source/local/, server/src/main/kotlin/eu/kanade/tachiyomi/source/local/filter/, server/src/main/kotlin/eu/kanade/tachiyomi/source/local/image/, server/src/main/kotlin/eu/kanade/tachiyomi/source/local/io/, server/src/main/kotlin/eu/kanade/tachiyomi/source/local/loader/, server/src/main/kotlin/eu/kanade/tachiyomi/source/local/metadata/, server/src/main/kotlin/eu/kanade/tachiyomi/source/model/, server/src/main/kotlin/eu/kanade/tachiyomi/source/online/, server/src/main/kotlin/suwayomi/tachidesk/global/, server/src/main/kotlin/suwayomi/tachidesk/global/controller/, server/src/main/kotlin/suwayomi/tachidesk/global/impl/, server/src/main/kotlin/suwayomi/tachidesk/global/impl/sync/, server/src/main/kotlin/suwayomi/tachidesk/global/impl/util/, server/src/main/kotlin/suwayomi/tachidesk/graphql/, server/src/main/kotlin/suwayomi/tachidesk/graphql/controller/, server/src/main/kotlin/suwayomi/tachidesk/graphql/dataLoaders/, server/src/main/kotlin/suwayomi/tachidesk/graphql/directives/, server/src/main/kotlin/suwayomi/tachidesk/graphql/mutations/, server/src/main/kotlin/suwayomi/tachidesk/graphql/queries/, server/src/main/kotlin/suwayomi/tachidesk/graphql/queries/filter/, server/src/main/kotlin/suwayomi/tachidesk/graphql/server/, server/src/main/kotlin/suwayomi/tachidesk/graphql/server/subscriptions/, server/src/main/kotlin/suwayomi/tachidesk/graphql/subscriptions/, server/src/main/kotlin/suwayomi/tachidesk/graphql/types/, server/src/main/kotlin/suwayomi/tachidesk/manga/, server/src/main/kotlin/suwayomi/tachidesk/manga/controller/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/handlers/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/chapter/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/fileProvider/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/fileProvider/impl/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/download/model/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/extension/github/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/sync/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/dto/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/bangumi/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/bangumi/dto/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/kitsu/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/kitsu/dto/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangabaka/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangabaka/dto/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangaupdates/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/mangaupdates/dto/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/model/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/myanimelist/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/shikimori/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/shikimori/dto/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/update/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/, server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/source/, server/src/main/kotlin/suwayomi/tachidesk/manga/model/dataclass/, server/src/main/kotlin/suwayomi/tachidesk/manga/model/table/, server/src/main/kotlin/suwayomi/tachidesk/manga/model/table/columns/, server/src/main/kotlin/suwayomi/tachidesk/opds/, server/src/main/kotlin/suwayomi/tachidesk/opds/controller/, server/src/main/kotlin/suwayomi/tachidesk/opds/dto/, server/src/main/kotlin/suwayomi/tachidesk/opds/impl/, server/src/main/kotlin/suwayomi/tachidesk/opds/repository/, server/src/main/kotlin/suwayomi/tachidesk/opds/util/, server/src/main/kotlin/suwayomi/tachidesk/server/, server/src/main/kotlin/suwayomi/tachidesk/server/database/, server/src/main/kotlin/suwayomi/tachidesk/server/settings/, server/src/main/kotlin/suwayomi/tachidesk/server/user/, server/src/main/kotlin/suwayomi/tachidesk/server/util/, server/src/main/kotlin/suwayomi/tachidesk/util/ import each other (43912 lines). Port them as one piece?

> Yes: one piece in wave 5, no glue between its parts

