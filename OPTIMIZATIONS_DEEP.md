# Suwayomi-Server Rust Port — Deep Second-Pass Pareto Optimization Guide

> **Companion to:** [`rust/OPTIMIZATIONS.md`](OPTIMIZATIONS.md) (Pass 1, Items #1–#32).  
> **Scope:** Non-overlapping discoveries AND deeper engine-, layout-, network-, and algorithm-level optimizations across `rust/core` (`suwayomi-core`), `rust/app` (`suwayomi-server`), and `rust/source-api` (`suwayomi-source-api`). Items that extend a Pass 1 area carry an explicit `Deepens: OPTIMIZATIONS.md #N` cross-link.  
> **Optimization Lens:** Systems/layout/runtime internals (SQLite/Turso triggers & storage, struct/enum byte layout, image resampling, HTTP client/TLS/HTTP2/compression pooling, WebSocket/channel backpressure, startup critical path, unbounded state) **plus** remaining Kotlin/Java parser & algorithmic carryovers — Pareto-weighted for a **500–5,000+ manga / 50,000+ chapter self-hosted server**.  
> **Hard Constraints (`rust/AGENTS.md`, `rust/research/turso.md`):**
> - Zero `unsafe` (`unsafe_code = "forbid"` in all crates); vetted safe crates allowed (`fast_image_resize` safe API, `compact_str`, `smallvec`, `arc-swap`, `dashmap`, `parking_lot`, `socket2`).
> - Zero production `.unwrap()` / `.expect()` / `panic!()`.
> - `turso = { version = "=0.9.0-pre.8", default-features = false }` (never enable Turso's C `mimalloc` or `tls-aws-lc`); `reqwest = "0.12"`.
> - 554/554 `app replay` parity (contract/public-field/trigger-removal changes tagged **`[ADR required]`**).
> - **Never run against `%LOCALAPPDATA%\Tachidesk`**: always pass `-Dsuwayomi.tachidesk.config.server.rootDir=<scratch>` or use `cmd /c record-server-rust.cmd`.

---

## Executive Summary: Pass 2 Pareto Impact Matrix

| Rank | Tier | Optimization | Category | Impact | Effort | Key Gain (5k Manga / 50k Chapters) | Deepens | Status |
|---:|---|---|---|---|---|---|---|---|
| **1** | **T1** | SyncYomi `AFTER` Trigger Write Amplification & Hidden Double-Cascade Chains | DB / Write I/O | Critical | Low–Med | Cuts 2×–3× B-tree/WAL write amplification; eliminates 55k–75k+ trigger `UPDATE`s on backup restore | — | Drop-in |
| **2** | **T1** | `FirstRowPerPartition` Direction Mismatch (5,000 Temp Sorts), `NULLS LAST`, `LEFT JOIN` & `LastRead` Two-Phase | DB / GraphQL | Critical | Low–Med | Eliminates 5,000 temp sorts across 50k chapters on every library load via DESC index | `#1, #8` | Drop-in |
| **3** | **T1** | Startup Critical Path: Background WebUI GitHub Validation/Update, `tokio::try_join!` Boot & Tokio Pool Cap | Startup / Runtime | Critical | Low–Med | Fixes 24–36 s offline boot hang (0.5–3 s online); parallelizes DB/WASM/i18n/prefs; caps blocking pool 512→32 | `#13, #21` | Drop-in |
| **4** | **T1** | Thumbnail Resizer: Concurrency Semaphore, Singleflight, Safe `fast_image_resize` + `into_rgb8()`, `resized/` Eviction & 0-Byte 200 Bug | Media / Memory | Critical | Med | Prevents 1.8–2.4 GB RSS spike & corrupt-JPEG race; 5–15× faster SIMD resize; fixes unbounded disk leak | `#6, #19` | Drop-in |
| **5** | **T1** | Remove Per-Request `reqwest::Client::new()` (`KoreaderSync`, 10 Hot Sites) & Consolidate 7 Untuned HTTP Pools | HTTP / TLS / Mem | Critical | Low | Stops TLS/pool init on every page read & OPDS feed; shares 1 tuned pool with timeouts & keep-alive | `#14, #22` | Drop-in |
| **6** | **T1** | GraphQL Body OOM (`DefaultBodyLimit::disable()`), Triple-Buffered Uploads, LRU `ASSET_CACHE` (2.8 GB Cap) & Unbounded Cache/Map Leaks | Security / Mem | Critical | Low–Med | Eliminates OOM vector, 300 MB upload spikes, 2.8 GB asset cache ceiling & 6 permanent memory leaks | `#13, #21, #22` | Drop-in |
| **7** | **T1** | Broadcast Ring Buffers (`broadcast(64)` → `watch<Arc<T>>`), `DownloadQueue` 0-Sub Clone, `Lagged` Resync & Idle Updater Worker Cleanup | Concurrency / Mem | Critical | Low–Med | 64× less snapshot RAM (64–320 MB → ~1–5 MB); fixes silent UI desync & permanent idle worker leak | `#5` | Drop-in |
| **8** | **T1** | `AUTOINCREMENT` on 9 Internal Tables, `page` `UNIQUE(chapter, "index")` Flip (1.25M Rows), `usercode` FK Index & Redundant `DELETE FROM page` | DB / Storage | High | Low | Eliminates 50k–1.25M `sqlite_sequence` updates; cuts `page` B-tree indexes from 2–3 → 1 (−50–67% write I/O) | `#1` | Drop-in |
| **9** | **T2** | Oversized Unions/Structs/Futures: `Node` (1,072→72 B), `Backup` (1,648→112 B), `Mutation` 3.1 KB Future & `Preference` (232→88 B) | Memory Layout | High | Low | Cuts 50k-chapter `Vec<Node>` from 53.6 MB → 800 KB (−93%); shrinks every GraphQL mutation future by >2 KB | — | Drop-in |
| **10** | **T2** | WebSocket Backpressure (`mpsc::channel(64)` + Write Timeout), `graphql-transport-ws` Ping/Pong, `operations` Cleanup & Direct WS JSON | WebSocket / Mem | High | Low–Med | Stops slow-client OOM, zombie WS leaks, spurious 4409 errors & per-frame `Value` DOM double-serialization | `#8` | Drop-in |
| **11** | **T2** | Compress OPDS XML (`application/xml`, `opensearchdescription+xml`), 1 KB `SizeAbove` Floor, `axum` HTTP/2 & TCP Keep-Alive | HTTP / Bandwidth | High | Low | 8–12× smaller OPDS XML over WAN; unblocks 6-conn HTTP/1.1 browser grid cap; evicts half-open NAT sockets | — | Drop-in |
| **12** | **T2** | GraphQL Row Decoding Over-Fetching: Skip Unselected `description` (10 MB), Lazy `thumbnail_url`/`genre`/`repo`, `Box<str>`/`Arc<str>` & Move | GraphQL / Mem | High | Low–Med | Cuts ~50k–82.5k heap allocs/query & skips SQLite overflow-page reads on 5k-manga library grid (0 schema change) | `#8` | Drop-in |
| **13** | **T2** | Zero-Alloc `"{}"` Memo Fast Paths (55k+ Rows), No-Clone `serialize_memo_map`, Wire-Identical `BackupChapter` Scalars & `Bytes::from_static` | CPU / Protobuf | High | Trivial–Low | Eliminates 55k+ `serde_json::from_str("{}")` parses, 55k `b"{}".to_vec()` allocs & 2–6 MB backup RAM | `#2, #25` | Drop-in |
| **14** | **T2** | `manga/` Over-Work: Skip 1,000-Chapter Load+RPC When `fetch_chapters == false`, 1-Pass `get_manga_full`, Browse Diff & `FilterCache` | DB / WASM RPC | High | Low–Med | Eliminates 1k-chapter SQL+JSON RPC on detail-only fetches, 4-scan `get_manga_full` & per-page `source.filters()` | `#17` | Drop-in |
| **15** | **T2** | Bucketed Parameterized `IN (?1..)` Replacing 30 KB Literal SQL Across 25+ DataLoaders | DB / Compilation | High | Low–Med | Restores 100% prepared-statement cache hits across all batch sizes (6 buckets) & drops redundant `HashSet` | `#11, #26` | Drop-in |
| **16** | **T2** | Covering Index Counts (Drop Redundant `manga`/`category` FK Joins) & Skip Wasted Default-Category Query | DB / Planner | High | Low | Eliminates 15k PK joins/category view; turns `MangaCountForCategory` into 100% index-only covering scan | — | Drop-in |
| **17** | **T2** | SyncYomi Carryovers: Unconditional 50k-Chapter Clone in `ensure_not_empty`, Gzip-Then-Gunzip, Encode-and-Discard `decode_remote` & `java_long` | Memory / CPU | High | Low | Eliminates 2 full 50k-chapter clones + 2 multi-MB gzip passes per sync push/pull | `#22` | Drop-in |
| **18** | **T2** | Deeper `util/chapter.rs`: Zero-Alloc UTF-8 `remove_unwanted` (100% UTF-16 Equivalent), `Cow` Whitespace Filter & Single-Pass Number Scan | Algorithm / Mem | High | Low | Eliminates `Vec<u16>` + `String::from_utf16_lossy` even on non-ASCII & halves scans on 90%+ single-number chapters | `#10` | Drop-in |
| **19** | **T3** | OPDS RFC 4647 Locale Matcher (Replace 2D DP `Vec<Vec<bool>>` + Inner-Loop `language_tag()`), Move-by-Value `FeedBuilder` & Genre Count | Algorithm / Mem | High | Low–Med | Cuts ~1,700 locale allocs/req → ~5, ~30k genre allocs → 50, ~1,300 facet allocs → ~110 & drops full-feed clone | `#15, #20` | Drop-in |
| **20** | **T3** | Tracker Parallel 2-RTT HTTP (`MangaBaka`, `MangaUpdates`, `Shikimori`), Cached Kitsu Algolia Key, `to_int`/`index_to_score`, MAL Search & `logout` | HTTP / Algorithm | High | Low | 2× faster tracker sync/search; eliminates 92–101 `String` allocs/score, `format!`-to-int & 2× logout disk flush | `#22, #27, #28` | Drop-in |
| **21** | **T3** | Streaming EPUB XML Extraction (No 200-Page XHTML / `content.opf` DOM), Zero-Alloc `parse_java_date` & `&[u8]` + `u32` Bitmask `ComicInfo` | Algorithm / Mem | High | Low–Med | Stops parsing 95% of `content.opf` & building DOMs for 200 XHTML pages; 0 tag `String` allocs in `ComicInfo` | `#28` | Drop-in |
| **22** | **T3** | Box Oversized `Error` Enums (`turso::Error` 48 B, `HoconError` 72 B, `ZipError` 32 B/align-16) & `ExtensionInfo`/`TrackSearch` Compact Layout | Memory Layout | Med–High | Low | Shrinks `Result<i32, Error>` from 56–72 B → 16 B (fits in 2 registers); cuts ~9k allocs/extension store refresh | `#22, #26` | Drop-in |
| **23** | **T3** | GraphQL Filter/Cursor SQL (`UPPER()` Before ASCII `LIKE`, Seekable Keyset `OR`), `limit_depth` + AST Cache, `&'static` Guard & Byte `Duration` | DB / GraphQL | Med–High | Low | Stops allocating `UPPER(col)` on every scanned row; unlocks keyset range seeks; eliminates per-call guard `Vec` | `#1` | Drop-in |
| **24** | **T3** | `config/` $O(K^2 L)$ Full-Document Re-Parse Upgrade Loop, `LazyLock` `REFERENCE` HOCON Cache & Borrowing `editor.rs` Scanner | Algorithm / Boot | Med–High | Low | Cuts config upgrade from 4,225 field parses / ~800 KB copy → 1 pass; removes double `REFERENCE` parse | `#9` | Drop-in |
| **25** | **T3** | KOReader 8-Query `sync_settings` → 1 Query, Stack `[u8; 1024]` `hash_reader` + `spawn_blocking`, & Direct Numeric Casts | DB / I/O / CPU | Med–High | Low | Cuts 8 sequential SQLite queries → 1 per sync; eliminates 12 `Vec` allocs/hash & string-roundtrip `as f32` | `#3, #17, #22` | Drop-in |
| **26** | **T3** | DB Planner Stats (`ANALYZE`), WAL Lifecycle (`wal_autocheckpoint` / `TRUNCATE`), 8 KB Fresh `page_size` & `INFLIGHT` Uncontended Clone Skip | DB / Memory | Med–High | Low | Keeps WAL bounded after bulk writes; feeds cardinality stats to planner; skips multi-MB clone when 0 waiters | `#6, #11` | Drop-in |
| **27** | **T4** | Public Domain Struct Boxing (`memo: Option<Box<Map>>`, `Option<Box<ChapterSummary>>`, `CompactString`/`Arc<str>`) | Memory Layout | Critical | Med | Shrinks `Chapter` 240→152 B, `MangaData` 616→288 B, `Manga` 368→208 B, `SChapter` 144→80 B (−67% allocs) | `#25` | **`[ADR required]`** |
| **28** | **T4** | Move SyncYomi Versioning Into Rust Write Paths (Drop `AFTER UPDATE` Triggers) & Evaluate App-Level Global Allocator (`mimalloc`/`jemalloc`) | DB / Allocator | High | Med | Eliminates remaining 2× write amplification on every page turn/mark-read; cuts allocator contention in `app` | `#1` | **`[ADR required]`** |

### Verified 64-Bit Dependency Type Sizes (Audited Directly From `CARGO_HOME` Sources)
| Type | Current Size (64-bit) | Align | Why |
|---|---:|---:|---|
| `serde_json::Map<String, Value>` (`preserve_order` ON) | **72 B** | 8 | `IndexMap` = `HashTable` (32) + `Vec` (24) + `RandomState` (16) *(vs **24 B** `BTreeMap` without `preserve_order`)* |
| `serde_json::Value` (`preserve_order` ON) | **80 B** | 8 | 72 B `Object` + 8 B tag *(vs **32 B** without `preserve_order`)* |
| `turso::Error` (`0.9.0-pre.8`) | **48 B** | 8 | Unboxed `BatchStatementFailed { usize, Box<Error>, Vec<_> }` + tag |
| `hocon::HoconError` (`1.14.4`) | **72 B** | 8 | Unboxed `Resolve(ResolveError)` = 2×`String` + 2×`usize` + tag |
| `zip::result::ZipError` (`9.9.0`) | **32 B** | **16** | `DecompressedSizeLimitExceeded { size: u128, limit: u64 }` |
| `reqwest::Error` / `prost::DecodeError` | **8 B** | 8 | Already internally boxed (`Box<Inner>`) — **do not double-box** |
| `graphql::Node` union | **1,072 B** | 16 | Embeds unboxed `PartialSettingsType` (1,056 B) & `SettingsType` (992 B) |
| `backup::Backup` struct | **~1,648 B** | 8 | Embeds unboxed `Option<BackupServerSettings>` (1,288 B) + `Option<BackupUserSettings>` (256 B) |

```mermaid
xychart-beta
    title "Pass 2 Pareto Cumulative Impact by Tier (Deep Audit)"
    x-axis ["Tier 1 (#1-8)", "Tier 2 (#9-18)", "Tier 3 (#19-26)", "Tier 4 ADR (#27-28)"]
    y-axis "Cumulative % of Pass 2 Gain" 0 --> 100
    bar [64, 24, 7, 5]
    line [64, 88, 95, 100]
```

---

## Tier 1 — Critical Engine, Startup, Memory & Concurrency Wins (Items #1–#8)

### #1. SyncYomi `AFTER` Trigger 2×–3× Write Amplification & Hidden Double-Cascade Chains
- **Category:** Database / Write Amplification | **Impact:** Critical | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/db/schema.sql:287-350` (all 12 `AFTER` triggers)
  - `rust/core/src/backup/handlers/manga.rs:601, 721-728, 848-856, 884, 1051`
  - `rust/core/src/chapter/ops.rs:692-698`

#### Deep Diagnosis (5,000 Manga / 50,000 Chapters)
Because SQLite/Turso `BEFORE` triggers cannot rewrite `NEW`, all 12 H2 Java `BEFORE` triggers were ported to `AFTER ... BEGIN UPDATE ... WHERE id = NEW.id; END` — causing **2× to 3× B-tree/WAL write amplification on every user-state write even when SyncYomi is never used**:
1. **55,000+ post-`INSERT` rewrites on normal backup restore (`schema.sql:300-304, 313-317`):** Every `INSERT INTO chapteruser` / `mangauser` with `is_syncing = 0` fires an immediate second PK lookup + full-row rewrite + WAL frame write (`backup/handlers/manga.rs:601,721` passes `is_syncing = 0`).
2. **Hidden double-trigger cascade chain (3 writes per 1 logical write!):** Zero Rust queries manually update `version` outside SyncYomi restore. The only reason `update_manga_user` (`schema.sql:306`) includes `OR OLD.version IS NOT NEW.version` is so the 5 cross-table triggers (`categorymanga` insert/delete, `trackrecord` insert/update/delete) — which only set `version = version + 1` — cascade into `update_manga_user` to stamp `last_modified_at = unixepoch()` (`rust/research/turso.md:96-97` confirms Turso fires *other* `UPDATE` triggers on the same table!). Even `update_manga_bump_user_versions` (`schema.sql:329`), which ALREADY sets `last_modified_at = unixepoch()`, still cascades into `update_manga_user` for a 2nd `UPDATE mangauser`! Restoring 10k `categorymanga` + 5k `trackrecord` rows fires **30,000 `UPDATE mangauser` writes instead of 15,000** (or 0 if batched).
3. **Unguarded `trackrecord_update_manga_version` (`schema.sql:343-346`):** Has NO `WHEN` guard at all — even an identical `UPDATE trackrecord` fires **2** `UPDATE mangauser` writes.

#### Before
```sql
-- rust/core/src/db/schema.sql:300-346
CREATE TRIGGER insert_manga_user_last_modified_at AFTER INSERT ON mangauser
WHEN NOT NEW.is_syncing
BEGIN
    UPDATE mangauser SET last_modified_at = unixepoch() WHERE id = NEW.id;
END;
CREATE TRIGGER update_manga_user AFTER UPDATE ON mangauser
WHEN NOT NEW.is_syncing AND (OLD.in_library IS NOT NEW.in_library OR OLD.in_library_at IS NOT NEW.in_library_at OR OLD.version IS NOT NEW.version)
BEGIN
    UPDATE mangauser SET
        version = CASE WHEN OLD.in_library IS NOT NEW.in_library OR OLD.in_library_at IS NOT NEW.in_library_at THEN NEW.version + 1 ELSE NEW.version END,
        last_modified_at = unixepoch()
    WHERE id = NEW.id;
END;
CREATE TRIGGER insert_manga_category_update_version AFTER INSERT ON categorymanga
BEGIN
    UPDATE mangauser SET version = version + 1 WHERE manga = NEW.manga AND user_id = NEW.user_id AND NOT is_syncing;
END;
CREATE TRIGGER trackrecord_update_manga_version AFTER UPDATE ON trackrecord
BEGIN
    UPDATE mangauser SET version = version + 1 WHERE manga = NEW.manga_id AND user_id = NEW.user_id AND NOT is_syncing;
END;
```

#### After
```sql
-- 1. Stamp last_modified_at directly in cross-table triggers & drop `OR OLD.version IS NOT NEW.version`
--    from update_manga_user / update_chapter_user (eliminates ALL double-cascades!):
CREATE TRIGGER update_manga_user AFTER UPDATE ON mangauser
WHEN NOT NEW.is_syncing AND (OLD.in_library IS NOT NEW.in_library OR OLD.in_library_at IS NOT NEW.in_library_at)
BEGIN
    UPDATE mangauser SET version = NEW.version + 1, last_modified_at = unixepoch() WHERE id = NEW.id;
END;

CREATE TRIGGER update_chapter_user AFTER UPDATE ON chapteruser
WHEN NOT NEW.is_syncing AND (OLD.read IS NOT NEW.read OR OLD.bookmark IS NOT NEW.bookmark OR OLD.last_page_read IS NOT NEW.last_page_read)
BEGIN
    UPDATE chapteruser SET version = NEW.version + 1, last_modified_at = unixepoch() WHERE id = NEW.id;
END;

CREATE TRIGGER insert_manga_category_update_version AFTER INSERT ON categorymanga
BEGIN
    UPDATE mangauser SET version = version + 1, last_modified_at = unixepoch()
    WHERE manga = NEW.manga AND user_id = NEW.user_id AND NOT is_syncing;
END;
-- (Same for delete_manga_category_update_version and trackrecord_{insert,update,delete}_manga_version;
--  add WHEN guard comparing tracked columns on trackrecord_update_manga_version.)

-- 2. Guard AFTER INSERT triggers with `AND NEW.last_modified_at = 0` so Rust INSERTs pass
--    `last_modified_at = now_epoch_secs()` directly (0 post-insert trigger UPDATEs!):
CREATE TRIGGER insert_manga_user_last_modified_at AFTER INSERT ON mangauser
WHEN NOT NEW.is_syncing AND NEW.last_modified_at = 0
BEGIN
    UPDATE mangauser SET last_modified_at = unixepoch() WHERE id = NEW.id;
END;

CREATE TRIGGER insert_chapter_user_last_modified_at AFTER INSERT ON chapteruser
WHEN NOT NEW.is_syncing AND NEW.last_modified_at = 0
BEGIN
    UPDATE chapteruser SET last_modified_at = unixepoch() WHERE id = NEW.id;
END;

-- 3. In non-sync backup restore, insert mangauser/chapteruser with `is_syncing = 1, last_modified_at = now`
--    and run one `UPDATE mangauser SET is_syncing = 0 WHERE is_syncing = 1` (+ chapteruser) at tx end ->
--    eliminates ALL 75,000+ trigger firings during backup restore while preserving exact version/timestamps!
```

#### Benchmark & Verification Harness
Run `cargo test --manifest-path rust/core/Cargo.toml db::tests` (verifying all SyncYomi trigger semantics) and compare WAL file byte size (`database.db-wal`) + wall time after restoring a 1,000-manga / 50,000-chapter backup (expected: ~40–50% smaller WAL and 1.5–2× faster bulk insert).

---

### #2. `FirstRowPerPartition` Direction Mismatch (5,000 Temp Sorts/Load), Redundant `NULLS LAST`, `LEFT JOIN` & `LastRead` Two-Phase
- **Category:** Database / GraphQL Loaders | **Impact:** Critical | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #1, #8`
- **Locations:**
  - `rust/core/src/graphql/first_row_per_partition.rs:20-48`
  - `rust/core/src/graphql/loaders/chapter_data_loader.rs:252-484`
  - `rust/core/src/db/schema.sql:156-159`

#### Deep Diagnosis (5,000 Manga / 50,000 Chapters)
All 6 "top-1 chapter per manga" GraphQL DataLoaders (`LastRead`, `LatestRead`, `LatestFetched`, `LatestUploaded`, `FirstUnread`, `HighestNumbered`) use `FirstRowPerPartition`, which hits **four SQL/index-planning defects**:
1. **Mixed-direction sort defeats `chapter_manga_source_order` (`chapter_data_loader.rs:353`):** Generated SQL is `ORDER BY chapter.source_order DESC, chapter.id ASC LIMIT 1`. `schema.sql:156` indexes `(manga, source_order)` ASC, whose implicit trailing rowid is `id ASC` — scanning in reverse yields `(source_order DESC, id DESC)`, **NOT `id ASC`**! Because `(manga, source_order)` is non-unique, SQLite/Turso **materializes and temp-sorts all chapters of every manga (5,000 temp sorts across 50,000 rows)** on every library load! A `DESC` index `ON chapter (manga, source_order DESC)` stores `(manga ASC, source_order DESC, id ASC)` — an **exact 1-leaf forward seek with 0 sorting**!
2. **Redundant `DESC NULLS LAST` on `NOT NULL` `chapter_number` (`chapter_data_loader.rs:476`):** `chapter.chapter_number` is `REAL NOT NULL` and filtered `> 0.0`, yet `DESC NULLS LAST` blocks index sort elision on `(manga, chapter_number DESC, source_order DESC)`.
3. **`LEFT JOIN chapteruser` when filtering `WHERE chapteruser.read = 1` (`chapter_data_loader.rs:266, 354`):** Prevents driving sparse read queries via `INNER JOIN`.
4. **Unindexed `LastReadChapterForMangaDataLoader` (`chapter_data_loader.rs:316-328`):** Orders by `chapteruser.last_read_at DESC NULLS LAST, chapter.source_order DESC, chapter.id ASC` with no filter — running 5,000 correlated subqueries scanning all 50k chapters + 50k `chapteruser` probes AND re-joining `chapter`+`chapteruser` a second time in the outer query!

#### Before
```rust
// rust/core/src/graphql/loaders/chapter_data_loader.rs:349-358, 471-482
first_chapter_per_manga(&self.db, keys, self.user_id,
    &[("chapter.source_order", SortOrder::Desc)],
    Some("chapteruser.read = 1"), true) // LEFT JOIN + mixed (source_order DESC, id ASC)!
...
first_chapter_per_manga(&self.db, keys, self.user_id,
    &[("chapter.chapter_number", SortOrder::DescNullsLast), ("chapter.source_order", SortOrder::Desc)],
    Some("chapter.chapter_number > 0.0"), false)
```

#### After
```sql
-- Exact forward-scan match for `ORDER BY chapter.source_order DESC, chapter.id ASC LIMIT 1`:
CREATE INDEX IF NOT EXISTS idx_chapter_manga_source_order_desc ON chapter (manga, source_order DESC);
```
```rust
// 1. HighestNumberedChapterForMangaDataLoader: use SortOrder::Desc (chapter_number is NOT NULL > 0.0):
&[("chapter.chapter_number", SortOrder::Desc), ("chapter.source_order", SortOrder::Desc)]

// 2. LatestReadChapterForMangaDataLoader: use INNER JOIN chapteruser when filter requires chapteruser.read = 1.

// 3. LastReadChapterForMangaDataLoader: two-phase fast path —
//    Phase A: single query `INNER JOIN chapteruser WHERE chapteruser.user_id = ? AND chapteruser.last_read_at > 0`
//             pick max `(last_read_at, source_order, Reverse(id))` per manga in Rust (touches only read chapters, 0 correlated subqueries).
//    Phase B: only for manga IDs with 0 read chapters, run `FirstRowPerPartition` with `source_order DESC, id ASC`
//             hitting `idx_chapter_manga_source_order_desc` in 1 index leaf seek per manga!
```

#### Benchmark & Verification Harness
Verify `EXPLAIN QUERY PLAN` for `LatestReadChapterForMangaDataLoader` and `HighestNumberedChapterForMangaDataLoader` shows **zero `USE TEMP B-TREE FOR ORDER BY`**, and time all 6 loaders across 2,000 seeded manga / 50,000 chapters.

---

### #3. Startup Critical Path: Background WebUI GitHub Validation/Auto-Update, `tokio::try_join!` Boot & Tokio Pool Cap
- **Category:** Startup / Latency / Runtime | **Impact:** Critical | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #13, #21`
- **Locations:**
  - `rust/core/src/bootstrap.rs:237-333, 479-517`
  - `rust/core/src/webui/manager.rs:365-404`
  - `rust/core/src/source/wasm_extensions.rs:89-123`
  - `rust/app/src/main.rs:41-68`

#### Deep Diagnosis
1. **Live GitHub HTTPS calls (with 24–36 s offline hang!) block port 4567 on EVERY boot (`bootstrap.rs:292`, `webui/manager.rs:365-404`):** When local WebUI already exists, `setup_web_ui()` synchronously copies `webUI/` → `temp/webUI-serve` (10–30 MB), MD5-hashes every file on a Tokio thread, fetches GitHub `md5sum` with 3× retry backoff (**12 s**), and runs `check_for_update` (`autoUpdate = true` default: another **12 s** retry + possible zip download/extract/2nd copy) — **all before `TcpListener::bind`!** Online boot adds 0.5–3 s; offline/firewalled boot stalls **24–36+ seconds** before accepting a single connection!
2. **Strictly sequential startup (`bootstrap.rs:267-294, 489-504`):** `open_database`, `local_registry` (WASM JIT compilation), `Localization::initialize()` (parsing 17 XML bundles synchronously on Tokio worker), `FileStore::open("tracker.xml")`, `persisted_secret("jwt.xml")`, `TemporaryFileStorage::new()`, and `WebInterface::serve()` have zero dependencies on one another yet run sequentially.
3. **100+ autocommitted SQLite commits in `persist_wasm_extensions` (`wasm_extensions.rs:89-123`)** + blocking `restore_and_resume_downloads().await` before port bind.
4. **Default Tokio `max_blocking_threads(512)` (`app/src/main.rs:41`):** Lets bursts of thumbnail/CBZ/bcrypt blocking work spawn hundreds of OS threads and thrash RAM/CPU.

#### Before
```rust
// rust/core/src/bootstrap.rs:292-294, 489-504
let db = Arc::new(open_database(&root).await?);
let (registry, extensions) = local_registry(&layout, Arc::clone(&config)).await?;
crate::source::persist_wasm_extensions(&conn(&db).await?, &extensions).await?;
let services = Services::build(db, Arc::clone(&config), layout, sources).await?; // runs manager.setup_web_ui().await!
services.downloads.restore_and_resume_downloads().await?; // blocks TcpListener::bind!

// rust/app/src/main.rs:41
#[tokio::main]
async fn main() -> Result<(), Error> { ... }
```

#### After
```rust
// 1. Parallelize independent boot steps in rust/core/src/bootstrap.rs:
let (db, (registry, extensions), localization, tracker_prefs, jwt, files) = tokio::try_join!(
    open_database(&root),
    local_registry(&layout, Arc::clone(&config)),
    spawn_boot("localization", Localization::initialize),
    spawn_boot("tracker preferences", || FileStore::open(layout.settings.join("tracker.xml"))),
    spawn_boot("JWT secret", || persisted_secret(&layout.settings)),
    spawn_boot("temporary files", TemporaryFileStorage::new),
)?;
// Wrap persist_wasm_extensions in ONE `BEGIN IMMEDIATE ... COMMIT` transaction (100+ fsyncs -> 1!).
// If local WebUI already exists: run `serve()` in spawn_blocking and `tokio::spawn` GitHub `is_local_valid` +
// `check_for_update` in the background (swapping `ArcSwap<WebRoot>` if updated).
// Spawn `restore_and_resume_downloads()` in background right after router creation.

// 2. Explicit Tokio runtime builder in rust/app/src/main.rs:
fn main() -> Result<(), Error> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .max_blocking_threads(32)
        .thread_name("suwayomi-worker")
        .build()
        .map_err(Error::Serve)?;
    runtime.block_on(async_main())
}
```

#### Benchmark & Verification Harness
Time cold & warm boot to first HTTP `200 OK` on `/api/v1/about` with a scratch `rootDir` (both online and with network blocked / `127.0.0.1` proxy blackhole — expected: offline boot drops from 24–36 s → <200 ms!).

---

### #4. Thumbnail Resizer Overhaul: Bounded Concurrency Semaphore, Singleflight Coalescing, Safe SIMD `fast_image_resize` + `into_rgb8()`, `resized/` Disk Eviction & 0-Byte HTTP 200 Fix
- **Category:** Media / Memory / Concurrency / Disk | **Impact:** Critical | **Effort:** Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #6, #19`
- **Locations:**
  - `rust/core/src/rest/media.rs:23-25, 69-115, 153-180`
  - `rust/core/src/pages/thumbnail.rs:114-118`

#### Deep Diagnosis
1. **1.8–2.4 GB RSS spike (OOM risk):** Opening a 50–100 manga library grid submits 50–100 simultaneous thumbnail resizes to Tokio's uncapped blocking pool. Each `image::load_from_memory` decodes a 3000×4000 cover into a **36–48 MB** raw buffer, `resize` allocates a 2nd buffer, and `resized.to_rgb8()` (`media.rs:96`) **always clones** into a 3rd buffer!
2. **Zero singleflight deduplication + corrupt-JPEG race:** Concurrent requests for `(manga_id, hash)` decode+resize in parallel and race on non-atomic `tokio::fs::write(&resized_path, &out)` (`media.rs:109`). A concurrent reader seeing `!cached.is_empty()` serves a half-written corrupt JPEG with `Cache-Control: max-age=86400`!
3. **Scalar resampling + wasted decode on already-small JPEGs:** `FilterType::Triangle` runs scalar resampling (promoting RGB8→RGBA8) instead of safe SIMD `fast_image_resize` (**5–15× faster**, works directly on RGB8); `image::load_from_memory` re-sniffs magic bytes and decodes full pixels even for already-`<= 400px` JPEGs.
4. **Unbounded `resized/` disk leak:** Nothing in the entire codebase ever deletes from `resized/` — `clear_thumbnail` (`pages/thumbnail.rs:114-118`) ignores it completely, leaking old `{manga_id}_{old_hash}.jpg` files forever.
5. **Poisoned 0-byte 200 OK (`media.rs:113`):** `Err(_) => (Vec::new(), mime)` caches an empty 200 OK for 24 hours on `JoinError`.

#### Before
```rust
// rust/core/src/rest/media.rs:88-114
let resized = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, Vec<u8>> {
    let Ok(img) = image::load_from_memory(&bytes) else { return Err(bytes); };
    let resized = if img.width() > THUMB_MAX_WIDTH {
        img.resize(THUMB_MAX_WIDTH, u32::MAX, FilterType::Triangle)
    } else { img };
    let rgb = resized.to_rgb8(); // always clones even if already Rgb8!
    let mut out = Vec::with_capacity(original_len / 4);
    let mut encoder = JpegEncoder::new_with_quality(&mut out, THUMB_JPEG_QUALITY);
    if encoder.encode_image(&rgb).is_ok() && out.len() < original_len { Ok(out) } else { Err(bytes) }
}).await;
match resized {
    Ok(Ok(out)) => {
        let _ = tokio::fs::create_dir_all(&resized_dir).await;
        let _ = tokio::fs::write(&resized_path, &out).await; // non-atomic race!
        (out, "image/jpeg".to_owned())
    }
    Ok(Err(original)) => (original, mime),
    Err(_) => (Vec::new(), mime), // poisoned 0-byte 200 OK!
}
```

#### After
```rust
static RESIZE_PERMITS: LazyLock<tokio::sync::Semaphore> = LazyLock::new(|| {
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    tokio::sync::Semaphore::new(cores.clamp(2, 4)) // caps decode RSS <= ~192 MB!
});

// 1. Singleflight coalescing on (manga_id, hash) via watch::channel<Option<Arc<Vec<u8>>>>.
// 2. Inside spawn_blocking (after acquiring RESIZE_PERMITS):
//    - Check header dimensions first via ImageReader::with_format(Cursor::new(&bytes), fmt).into_dimensions():
//      if mime == "image/jpeg" && w <= THUMB_MAX_WIDTH { return Err(bytes); } // 0 decode/re-encode!
//    - Resize with safe `fast_image_resize::Resizer::new()` (AVX2/SSE4.1/NEON, 5-15x faster) directly on Rgb8,
//      or `resized.into_rgb8()` (zero-copy when already Rgb8).
// 3. Write atomically to `{manga_id}_{hash}.{tid}.tmp` -> `tokio::fs::rename` -> delete old `{manga_id}_*.jpg`
//    siblings (also delete `{manga_id}_*.jpg` inside `pages::thumbnail::clear_thumbnail`!).
// 4. On JoinError, return Err(RestError::Internal(...)) instead of 0-byte HTTP 200.
```

#### Benchmark & Verification Harness
Fire 60 concurrent cold `GET /api/v1/manga/:id/thumbnail` requests on 3000×4000 test covers while tracking peak RSS and p99 latency (expected: peak RSS drops from ~2 GB → <250 MB; 5–15× faster CPU resize; zero truncated JPEGs under concurrent load).

---

### #5. Remove Per-Request `reqwest::Client::new()` Across 10 Hot Sites (`KoreaderSync`) & Consolidate 7 Untuned HTTP Client Pools
- **Category:** HTTP / TLS / Memory / Latency | **Impact:** Critical | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #14, #22`
- **Locations:**
  - `rust/core/src/koreader/service.rs:30, 34-49, 153-156, 269, 280, 295` (**10 production call sites:** `rest/chapter_page.rs:115`, `opds/builder/mod.rs:182, 197`, `graphql/api_manga/chapter_mutation.rs:376`, `koreader_runtime.rs:140`, `koreader_sync_{mutation,query}.rs`)
  - `rust/core/src/bootstrap.rs:243, 290, 322`
  - `rust/core/src/webui/client.rs:77-89`, `rust/core/src/track/http.rs:148-153`, `rust/core/src/extension/fetch.rs:18`, `rust/core/src/source/host_http.rs:208-235`
  - `rust/core/src/graphql/api_user/info_query.rs:134-138` (sequential GitHub checks)

#### Deep Diagnosis
1. **Per-request `reqwest::Client::new()` on 10 hot paths (`koreader/service.rs:47`):** Every single page read with `?updateProgress=true`, every OPDS chapter/metadata feed, and every chapter read mutation instantiates a brand-new `reqwest::Client::new()` (initializing OS TLS root certs + hyper pool!) **solely to construct a `reqwest::Request` that is sent via `self.transport`'s DIFFERENT client**, and immediately drops it — **even when KOReader sync is disabled**!
2. **7+ separate untuned `reqwest::Client` pools:** `bootstrap.rs:243`, `webui/client.rs:78`, `track/http.rs:151`, `extension/fetch.rs:18`, `host_http.rs:228`, `host_http.rs:233` (`solver_client`, created even when FlareSolverr is disabled!), and `webui/app_mutex.rs:81`. Each duplicates OS TLS trust stores, session caches, and TCP pools (e.g., `WebUiClient` & `ServerUpdateSource` hit `api.github.com` through separate pools) and configures **zero** `connect_timeout`, `read_timeout`, `tcp_nodelay`, `tcp_keepalive`, or `pool_max_idle_per_host`!

#### Before
```rust
// rust/core/src/koreader/service.rs:41-48, 153-156
Self {
    conn, config, transport, downloads_root, os_name,
    client: Client::new(), // full TLS + pool init on EVERY page turn / OPDS feed!
}
...
let Ok(request) = push_request(&self.client, &settings, &payload) else { return Ok(()); };
let _ = self.transport.send(request).await;

// rust/core/src/bootstrap.rs:243, 290, 322
let http = reqwest::Client::new();
WebUiClient::new(), // ignores WebUiClient::with_client()!
trackers: Arc::new(Trackers::new(HttpClient::new(), preferences)),
```

#### After
```rust
// 1. Delete `client: Client` from KoreaderSync; construct reqwest::Request directly in koreader/http.rs:
pub fn build_json_request(
    method: reqwest::Method,
    url: &str,
    headers: &[(reqwest::header::HeaderName, reqwest::header::HeaderValue)],
    body: Option<Vec<u8>>,
) -> Result<reqwest::Request, url::ParseError> {
    let mut req = reqwest::Request::new(method, url::Url::parse(url)?);
    for (k, v) in headers {
        req.headers_mut().insert(k.clone(), v.clone());
    }
    if let Some(bytes) = body {
        *req.body_mut() = Some(reqwest::Body::from(bytes));
    }
    Ok(req)
}

// 2. Single tuned shared reqwest::Client in bootstrap.rs passed to WebUiClient::with_client,
//    track::HttpClient::with_client, extension::fetch, and HostHttp::solver_client:
pub fn shared_http_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(60))
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(60))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(16)
        .build()
}
// Keep HostHttp::client separate ONLY for its per-host cookie_jar + mobile UA, with the same pool/timeout tuning.
// Also parallelize ServerUpdateSource::check (info_query.rs:134-138) via tokio::try_join!.
```

#### Benchmark & Verification Harness
Benchmark 1,000 `KoreaderSync::push_progress` calls when disabled (expected: ~200–800 ms of TLS init → <1 ms!) and verify `rg "reqwest::Client::new" rust/core/src` drops to 0 production sites.

---

### #6. GraphQL Body OOM (`DefaultBodyLimit::disable()`), Triple-Buffered Uploads, Byte-Budgeted LRU `ASSET_CACHE` & 6 Unbounded State Leaks
- **Category:** Security / Memory / Caching | **Impact:** Critical | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #13, #21, #22`
- **Locations:**
  - `rust/core/src/graphql/http.rs:50-115, 219, 399-419, 453-522`
  - `rust/core/src/graphql/api_jobs/{backup_mutation.rs:98-106, backup_query.rs:71-79}`
  - `rust/core/src/server/unmatched.rs:29-42, 233-255` (`ASSET_CACHE`)
  - `rust/core/src/extension/fetch.rs:20-29, 87-91, 140-153` (`STORE_HTTP_CACHE`)
  - `rust/core/src/backup/import.rs:45, 76-87` (`BackupImporter::states` — 0 prod callers of `remove_restore_state`!)
  - `rust/core/src/server/session.rs:17-58`, `rust/core/src/opds/builder/prefetch.rs:15-47`, `rust/core/src/source/{wasm.rs:186, host_http.rs:210-211}`

#### Deep Diagnosis
1. **Unauthenticated OOM vector (`graphql/http.rs:219, 400, 416`):** `DefaultBodyLimit::disable()` + `axum::body::to_bytes(..., usize::MAX)` lets even an unauthenticated `Visitor` POST a multi-GB JSON body and OOM-kill the server!
2. **Triple-buffered 100 MB multipart uploads (~300 MB peak RAM):** `parse_multipart_request` buffers the full upload into `field.bytes().await`, synchronously writes it to disk via `std::fs::write` on a Tokio worker, keeps `data: Bytes` alive in `UploadedPart`/`UploadValue`, and `backup_mutation.rs:102` copies it *again* via `read_to_end(&mut bytes)`!
3. **`ASSET_CACHE` up to ~2.8 GB worst-case RAM + thundering-herd `guard.clear()` (`unmatched.rs:29-42, 248-253`):** Count-only cap (256 × [8 MB raw + ~3 MB gzip]) allows ~2.8 GB, leaks stale WebUI paths across upgrades, wipes the entire cache at #256, and runs `precompress_gzip` synchronously even when `!can_cache` or client doesn't accept gzip!
4. **Six permanent unbounded memory/task leaks:**
   - `BackupImporter::states`: `remove_restore_state` is only called in unit tests — every restore leaks forever.
   - `STORE_HTTP_CACHE`: never pruned on `delete_store`, AND deep-clones all 1,500 `ExtensionInfo`s under mutex *before* checking if HTTP returns `304` vs `200`!
   - `WasmHost::components`: retains multi-MB Cranelift JIT `Component`s forever after extension upgrade/uninstall.
   - `SessionStore`: no max session cap (flood grows unboundedly for 30 min).
   - `opds/builder/prefetch.rs:31-46`: spawns **1,000s of parked `tokio::spawn` tasks** (each holding a cloned `OpdsDeps`) behind 3 semaphore permits, with uncapped `SCHEDULED`.
   - `TemporaryFileStorage` (`graphql/http.rs:56-103`) leaks `/tmp/Tachidesk-{uuid}` dirs + spawns a 24h sleep task per backup calling blocking `std::fs::remove_file`; `HostHttp::user_agents` has no host cap.

#### Before
```rust
// rust/core/src/graphql/http.rs:219, 400, 480-494
.layer(DefaultBodyLimit::disable())
let bytes = axum::body::to_bytes(request.into_body(), usize::MAX).await.map_err(|_| server_error())?;
...
let data: Bytes = field.bytes().await.map_err(|_| StatusCode::BAD_REQUEST)?;
std::fs::write(&temp_path, &data).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
// rust/core/src/extension/fetch.rs:87-90
let cached = STORE_HTTP_CACHE.lock().ok().and_then(|guard| guard.get(index_url).cloned()); // 1,500-item clone!
// rust/core/src/server/unmatched.rs:248-253
if can_cache && let Ok(mut guard) = ASSET_CACHE.write() {
    if guard.len() >= MAX_CACHED_ASSETS { guard.clear(); }
    guard.insert(path.to_path_buf(), asset);
}
```

#### After
```rust
// 1. Explicit per-content-type limits in graphql/http.rs:
const MAX_JSON_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_MULTIPART_BODY_BYTES: usize = 512 * 1024 * 1024;
// Stream multipart fields directly to tokio::fs::File (or pass Bytes zero-copy without redundant disk write
// + without `read_to_end` copy in backup_mutation.rs / backup_query.rs).

// 2. Byte-budgeted LRU ASSET_CACHE (e.g., 32 MB total across raw + gzip) + `invalidate_asset_cache()` on WebUI update;
//    only precompress gzip in spawn_blocking when `can_cache || accepts_gzip(headers)`.

// 3. STORE_HTTP_CACHE: store `Arc<CachedStoreEntry>` (O(1) clone!), read only `(etag, last_modified)` before HTTP,
//    cap at 16 stores, and evict in `extension::store::delete_store`.

// 4. Cap & evict all 5 remaining structures:
//    - BackupImporter::states: store `(BackupRestoreState, Instant)`, evict terminal states > 1h & cap at 64.
//    - WasmHost::components: call `evict(path)` on uninstall/upgrade.
//    - SessionStore: cap at 4,096 sessions (evict oldest `last_seen` when full after TTL sweep).
//    - opds/builder/prefetch.rs: replace per-chapter `tokio::spawn` with 3 fixed workers reading a bounded
//      `mpsc::channel<(i32, i32)>(256)` (`try_send`, drop on full) & cap `SCHEDULED` at 2,048.
//    - HostHttp::user_agents: cap at 512 hosts; TemporaryFileStorage: single lazy/periodic async reaper + Drop cleanup.
```

#### Benchmark & Verification Harness
Send a 32 MB JSON POST to `/api/graphql` (verify HTTP `413 Payload Too Large` without OOM), upload a 50 MB `.tachibk` while measuring peak RSS (expected: ~150 MB → ~55 MB), and run a 10,000-chapter OPDS prefetch burst verifying active Tokio task count stays ≤ 3.

---

### #7. Broadcast Ring Buffers (`broadcast(64)` → 1-Slot `watch<Arc<T>>`), `DownloadQueue` 0-Sub Clone Guard, `Lagged` Resync & Idle Updater Worker Cleanup
- **Category:** Concurrency / Memory / Correctness | **Impact:** Critical | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #5`
- **Locations:**
  - `rust/core/src/download/manager.rs:21, 26, 71-77, 89-137, 192-193`
  - `rust/core/src/update/updater.rs:29, 31-41, 171-172, 426-429, 509-537`
  - `rust/core/src/graphql/api_jobs/{download_subscription.rs:42-46,70-74, update_subscription.rs:42-46,69-73}`

#### Deep Diagnosis
1. **64× full-snapshot RAM ring buffers (`BROADCAST_CAPACITY = 64`):** `broadcast::channel<DownloadStatus>(64)` and `broadcast::channel<UpdateStatus>(64)` hold **up to 64 full deep-copied snapshots** simultaneously in RAM (**64–320 MB** for 1,000 queued chapters / 5,000 updating manga!) and deep-clone the entire snapshot $K$ times for $K$ connected subscribers.
2. **`DownloadQueue::notify_all_clients` clones full queue with 0 subscribers (`download/manager.rs:107-116`):** Mirrors the `Updater` bug from Pass 1 `#5` (which didn't cover `DownloadQueue`).
3. **Silent UI desync on `RecvError::Lagged(_)` (`download_subscription.rs:72`, `update_subscription.rs:71`):** Both modern subscriptions are **incremental delta streams**. Swallowing `Lagged(_)` permanently drops intermediate state transitions so WebUI progress bars freeze until reload.
4. **Permanent idle worker task leak & 5k-`Manga` 24/7 RAM retention (`update/updater.rs:518-536`):** `state.source_channels` holds `tx` forever so per-source worker loops never terminate (lines 532–533 `guard.source_channels.remove` are **unreachable dead code**!), and `tracker` + `skipped_mangas` pin 5,000 full `Manga` structs (~4–6 MB) in RAM for the entire 12-hour idle window between updates.

#### Before
```rust
// rust/core/src/download/manager.rs:112-116
if immediate {
    let status = build_status(state); // clones ENTIRE queue even when status_tx.receiver_count() == 0!
    let _ = state.status_tx.send(status);
}
// rust/core/src/graphql/api_jobs/download_subscription.rs:70-74
match rx.recv().await {
    Ok(updates) => return Some((DownloadUpdates::from(&updates), (None, rx))),
    Err(RecvError::Lagged(_)) => {} // silently corrupts incremental delta stream!
    Err(RecvError::Closed) => return None,
}
// rust/core/src/update/updater.rs:518-535
state.source_channels.insert(source_id.to_owned(), tx.clone());
let handle = tokio::spawn(async move {
    while let Some(job) = rx.recv().await { ... }
    guard.source_channels.remove(&source_key); // UNREACHABLE while map holds `tx`!
});
```

#### After
```rust
// 1. Replace broadcast::channel<DownloadStatus>(64) / UpdateStatus(64) with 1-slot watch::channel<Arc<T>>
//    (64x less RAM, O(1) Arc fanout, impossible to lag!).
// 2. Wrap delta broadcasts in Arc<DownloadUpdates> / Arc<UpdateUpdates> and guard with `receiver_count() > 0`.
// 3. On Err(RecvError::Lagged(_)) in download_subscription.rs / update_subscription.rs, immediately emit
//    a full resync snapshot (`get_download_updates(true)` / `updater.status()`).
// 4. Clean idle worker exit in update/updater.rs (drain try_recv under lock before removing source_key):
loop {
    let job = match rx.try_recv() {
        Ok(job) => job,
        Err(_) => {
            let mut guard = lock_state(&worker_inner);
            if let Ok(job) = rx.try_recv() {
                job
            } else {
                guard.source_channels.remove(&source_key);
                guard.worker_handles.retain(|h| !h.is_finished());
                break;
            }
        }
    };
    let Ok(_permit) = worker_inner.semaphore.acquire().await else { break; };
    process_job(&worker_inner, job).await;
}
// Also prune `tracker` / `skipped_mangas` after an idle TTL (e.g. 60 s after `was_last_job`) once no update runs.
```

#### Benchmark & Verification Harness
Simulate 100 rapid updates with a lagging subscriber and verify `download_subscription`/`update_subscription` emits a full resync (exact final state match); verify `worker_handles.len() == 0` and `source_channels.is_empty()` 100 ms after an update finishes.

---

### #8. `AUTOINCREMENT` `sqlite_sequence` Write Amplification on 9 Internal Tables, `page` Index Flip (1.25M Rows), `usercode` FK Index & Redundant `DELETE FROM page`
- **Category:** Database / Storage Internals | **Impact:** High | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #1`
- **Locations:**
  - `rust/core/src/db/schema.sql:29, 81, 90, 116, 130, 161, 180, 188-196, 216, 225`
  - `rust/core/src/chapter/ops.rs:314-323`

#### Deep Diagnosis (5,000 Manga / 50,000 Chapters / 1.25M Pages)
1. **`AUTOINCREMENT` on 9 internal tables whose `id` is NEVER client-visible:** `turso.md` trap 9 required `AUTOINCREMENT` only for client-visible IDs (`manga`, `chapter`, `category`, `trackrecord`, `tracksearch`, `useraccount`, `usercode`, `extension`, `extensionstore`), yet `schema.sql` put `AUTOINCREMENT` on **all 18 tables** — including the highest-churn internal tables: `page` (up to **1.25M rows**!), `chapteruser` (50k rows), `mangauser` (5k rows), `categorymanga` (15k rows), and all 5 `*meta` tables. Every `INSERT` into these 9 tables forces SQLite/Turso to update and WAL-journal `sqlite_sequence`!
2. **Flip `page` `UNIQUE` constraint to eliminate 1–2 B-trees on the largest table:** `schema.sql:194-196` declares `UNIQUE ("index", chapter)` PLUS `idx_page_chapter (chapter)`, and Pass 1 #1 suggested a 3rd index `(chapter, "index")`. Zero production queries use `ON CONFLICT ("index", chapter)` and every query filters `WHERE chapter = ? [ORDER BY "index"]`. Flipping to `UNIQUE (chapter, "index")` satisfies uniqueness, `ON DELETE CASCADE`, and `ORDER BY "index"` in **1 single B-tree index instead of 2–3** — cutting `page` write I/O and index disk size by **50–67%** across 1.25M rows!
3. **Missing FK index on `usercode(created_by)` (`schema.sql:29`):** Forces full table scan of `usercode` on user delete (`ON DELETE RESTRICT`).
4. **Redundant `DELETE FROM page` before `DELETE FROM chapter` (`chapter/ops.rs:314-323`):** `ON DELETE CASCADE` with `PRAGMA foreign_keys = ON` already cascades `page` deletions — deleting explicitly first probes the `page` B-tree twice per deleted chapter.

#### Before
```sql
-- rust/core/src/db/schema.sql:188-196
CREATE TABLE page (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    "index" INTEGER NOT NULL,
    url TEXT NOT NULL,
    image_url TEXT,
    chapter INTEGER NOT NULL REFERENCES chapter(id) ON DELETE CASCADE,
    UNIQUE ("index", chapter)
);
CREATE INDEX idx_page_chapter ON page (chapter);
```
```rust
// rust/core/src/chapter/ops.rs:314-322
conn.execute(&format!("DELETE FROM page WHERE chapter IN ({placeholders})"), params.clone()).await?;
conn.execute(&format!("DELETE FROM chapter WHERE id IN ({placeholders})"), params).await?;
```

#### After
```sql
-- Drop AUTOINCREMENT on the 9 internal tables (page, chapteruser, mangauser, categorymanga,
-- chaptermeta, mangameta, categorymeta, sourcemeta, globalmeta) and flip page UNIQUE:
CREATE TABLE page (
    id INTEGER PRIMARY KEY,
    "index" INTEGER NOT NULL,
    url TEXT NOT NULL,
    image_url TEXT,
    chapter INTEGER NOT NULL REFERENCES chapter(id) ON DELETE CASCADE,
    UNIQUE (chapter, "index")
);
CREATE INDEX IF NOT EXISTS idx_usercode_created_by ON usercode (created_by);
-- Update db/tests.rs:258 upsert target check to `("page", "chapter, \"index\"")`,
-- skip sqlite_sequence seeding for non-AUTOINCREMENT tables in h2migrate/import.rs,
-- and remove redundant `DELETE FROM page` at chapter/ops.rs:314-318.
```

#### Benchmark & Verification Harness
Insert 100,000 `page` rows + 50,000 `chapteruser` rows in `temp_db()` and compare insert time & DB file size before/after; verify `cargo test --manifest-path rust/core/Cargo.toml db chapter h2migrate`.

---

## Tier 2 — High-Impact Query, Serialization, Network & Memory Layout Wins (Items #9–#18)

### #9. Oversized Unions, Structs & Async Futures: `Node` (1,072→72 B), `Backup` (1,648→112 B), `Mutation` 3.1 KB Future & `Preference` (232→88 B)
- **Category:** Memory Layout / Stack & Heap Bloat | **Impact:** High | **Effort:** Low | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/graphql/node_list.rs:29-53, 64-76` (`Node`, `Edge`), `rust/core/src/graphql/macros.rs:128-138`
  - `rust/core/src/graphql/api_user/settings_mutation.rs:15-80, 83-111` (`set_settings` / `reset_settings` inside unboxed `Mutation`!)
  - `rust/core/src/backup/models.rs:101-114` (`Backup`), `rust/core/src/syncyomi/protocol.rs:56-61`
  - `rust/core/src/graphql/types/source_type.rs:362-432` (`Preference`), `rust/source-api/src/call.rs:8-46` (`Call` = 272 B)

#### Deep Diagnosis & Byte-Size Math (64-bit)
1. **GraphQL `Node` union = `1,072 BYTES` (44–67× variant inflation!):** `PartialSettingsType` (1,056 B, align 16) and `SettingsType` (992 B) are embedded **unboxed** inside `Node`. That pads `MangaUserType` (16 B) by **67×** and `ChapterUserType` (24 B) by **44.6×**! Every `Vec<Node>` built by `node_list_items!` for 50,000 chapters allocates **53.6 MB** instead of **800 KB**! Verified directly in `async-graphql 7.2.1` (`src/base.rs:153-243`): `Box<T>` natively implements `ObjectType` + `OutputType` with **100% identical GraphQL schema**.
2. **`Mutation::resolve_field` RPITIT future inflated to `~3.1 KB` for EVERY mutation:** Because `core/Cargo.toml:9` disables `async-graphql`'s `boxed-trait`, `Mutation::resolve_field` is one giant inline future enum sized to the largest mutation. `set_settings` holds `SetSettingsInput` (1,080 B) live across 3+ `.await` points (solely because `input.client_mutation_id` is read at line 77!) plus `SetSettingsPayload` (1,016 B) + `load_settings` (992 B)!
3. **`backup::Backup` = `~1,648 BYTES`:** Embeds unboxed `Option<BackupServerSettings>` (~1,288 B) + `Option<BackupUserSettings>` (~256 B), inflating async futures in `backup/import.rs`, `export.rs`, and `syncyomi/protocol.rs` (`MergeReply`). Prost's `#[prost(message, optional, boxed, ...)]` shrinks `Backup` to **112 B (−93%)** with **0 wire-format change**!
4. **GraphQL `Preference` = `232 B`** (boxing `EditText`/`List`/`MultiSelectList` → **88 B, −62%**); `source_api::Call` = **272 B** (boxing `SManga` → **56 B, −79%**, `[ADR required]` for public `source-api` enum).

#### Before
```rust
// rust/core/src/graphql/node_list.rs:29-53 — sizeof::<Node>() == 1,072 B!
#[derive(Union)]
pub enum Node {
    ChapterType(ChapterType),                         // 144 B -> padded to 1,072 B!
    MangaUserType(MangaUserType),                     //  16 B -> padded to 1,072 B!
    PartialSettingsType(PartialSettingsType),         // 1,056 B UNBOXED!
    SettingsType(SettingsType),                       //   992 B UNBOXED!
    // ...
}
// rust/core/src/backup/models.rs:110-113 — sizeof::<Backup>() == ~1,648 B!
#[prost(message, optional, tag = "9001")]
pub server_settings: Option<BackupServerSettings>,
#[prost(message, optional, tag = "9002")]
pub user_settings: Option<BackupUserSettings>,
```

#### After
```rust
// 1. rust/core/src/graphql/node_list.rs — sizeof::<Node>() drops 1,072 B -> 72 B (-93.3%), identical schema!
#[derive(Union)]
pub enum Node {
    CategoryMetaType(CategoryMetaType),
    CategoryType(CategoryType),
    ChapterMetaType(ChapterMetaType),
    ChapterType(Box<ChapterType>),
    ChapterUserType(ChapterUserType),
    DownloadType(DownloadType),
    DownloadUpdate(Box<DownloadUpdate>),
    ExtensionStoreType(Box<ExtensionStoreType>),
    ExtensionType(Box<ExtensionType>),
    GlobalMetaType(GlobalMetaType),
    MangaMetaType(MangaMetaType),
    MangaType(Box<MangaType>),
    MangaUserType(MangaUserType),
    PartialSettingsType(Box<PartialSettingsType>),
    PartialUserSettingsType(Box<PartialUserSettingsType>),
    SettingsType(Box<SettingsType>),
    SourceMetaType(SourceMetaType),
    SourceType(Box<SourceType>),
    TrackRecordType(Box<TrackRecordType>),
    TrackerType(Box<TrackerType>),
    UserSettingsType(Box<UserSettingsType>),
    UserType(UserType),
}

// 2. rust/core/src/backup/models.rs — sizeof::<Backup>() drops ~1,648 B -> 112 B (-93%), 100% wire-identical!
#[prost(message, optional, boxed, tag = "9001")]
pub server_settings: Option<Box<BackupServerSettings>>,
#[prost(message, optional, boxed, tag = "9002")]
pub user_settings: Option<Box<BackupUserSettings>>,

// 3. rust/core/src/graphql/api_user/settings_mutation.rs — drop 1,056 B input BEFORE .await & box slow-path future:
pub struct SetSettingsPayload {
    pub client_mutation_id: Option<String>,
    pub settings: Box<SettingsType>,
}
async fn set_settings(&self, ctx: &Context<'_>, input: SetSettingsInput) -> Result<SetSettingsPayload> {
    let SetSettingsInput { client_mutation_id, settings } = input;
    let values = partial_settings_to_map(&settings);
    drop(settings);
    Box::pin(set_settings_impl(ctx, client_mutation_id, values)).await
}
```

#### Benchmark & Verification Harness
Add compile-time `const _: () = assert!(std::mem::size_of::<Node>() <= 72);` and `assert!(std::mem::size_of::<Backup>() <= 128);` guards, plus verify `introspection_parity_tests` and `backup::tests` byte-for-byte wire parity.

---

### #10. WebSocket Backpressure, `graphql-transport-ws` Ping/Pong Zombie Eviction, `operations` Map Leak & Zero-DOM `NextFrame`
- **Category:** WebSocket / Memory / Concurrency | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #8`
- **Locations:** `rust/core/src/graphql/ws.rs:95-125, 173-226, 281-296, 309-365`

#### Deep Diagnosis
1. **Unbounded outbound channel = slow-client OOM (`ws.rs:175`):** `mpsc::unbounded_channel::<OutboundEvent>()` + zero `ws_tx.send` write timeout means a stalled mobile/Wi-Fi subscriber blocks the writer for up to 15+ min while update/download tasks pile up thousands of multi-hundred-KB JSON frames in RAM.
2. **Zero keep-alive / zombie eviction on modern `graphql-transport-ws` (`ws.rs:281-295`):** Keep-alive ONLY runs when `session.protocol == WsProtocol::GraphqlWs` (legacy)! Modern WebUI (`graphql-transport-ws`) receives **zero** WS `Ping` or protocol `ping` frames and has **zero** read/pong timeout, leaving half-open sockets holding `broadcast::Receiver`s and Tokio tasks forever.
3. **Permanent `session.operations` leak & spec bug (`ws.rs:100, 338-364`):** When a spawned operation stream finishes naturally and emits `"complete"`, nothing removes `id` from `session.operations` — leaking `AbortHandle`s forever and falsely closing the socket with `4409 Subscriber for {id} already exists` if the client reuses the ID!
4. **Per-frame `serde_json::Value` (`IndexMap`) DOM round-trip (`ws.rs:342, 351`):** Every subscription push builds a full `serde_json::Value` tree before serializing to `String` (and legacy `ka` re-serializes via `serde_json::to_string` every 30 s instead of a `&'static str`).

#### Before
```rust
// rust/core/src/graphql/ws.rs:175, 281-295, 340-363
let (tx, mut rx) = mpsc::unbounded_channel::<OutboundEvent>();
...
if session.protocol == WsProtocol::GraphqlWs && session.keep_alive.is_none() { ... }
...
let handle = tokio::spawn(async move {
    let mut stream = schema.execute_stream(request);
    while let Some(response) = stream.next().await {
        let server_msg = if response.errors.is_empty() {
            let payload = serde_json::to_value(&response).ok(); // full Value DOM per frame!
            ServerMessage::with_id(data_type, op_id.clone(), payload)
        } else { ... };
        if let Ok(json) = serde_json::to_string(&server_msg)
            && tx.send(OutboundEvent::Text(json)).is_err() { return; }
    }
    let complete = ServerMessage::with_id("complete", op_id, None);
    ...
});
session.operations.insert(id, handle.abort_handle()); // NEVER removed when stream finishes!
```

#### After
```rust
// 1. Bounded outbound channel + 15 s write timeout in writer task:
let (tx, mut rx) = mpsc::channel::<OutboundEvent>(64);
let writer = tokio::spawn(async move {
    while let Some(event) = rx.recv().await {
        let send_fut = match event {
            OutboundEvent::Text(text) => ws_tx.send(Message::Text(Utf8Bytes::from(text))),
            OutboundEvent::Ping => ws_tx.send(Message::Ping(Bytes::new())),
            OutboundEvent::Close(frame) => ws_tx.send(Message::Close(frame)),
        };
        if tokio::time::timeout(Duration::from_secs(15), send_fut).await.is_err() {
            break; // evict stalled client cleanly
        }
    }
});

// 2. Direct zero-DOM serialization for happy-path WS frames:
#[derive(Serialize)]
struct NextFrame<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    id: &'a str,
    payload: &'a async_graphql::Response,
}
// Use static strings for `ka`, `pong`, `connection_ack`.
// Enable 30 s WS Ping + 60 s idle/pong timeout on BOTH WsProtocol::GraphqlWs and GraphqlTransportWs.
// Remove finished operation IDs via an `Arc<StdMutex<HashMap<String, AbortHandle>>>` Drop guard (cap 64 ops/socket).
```

#### Benchmark & Verification Harness
Add integration tests in `graphql/ws.rs` verifying: (1) completed operation ID can be reused without 4409 and `operations.len() == 0`; (2) a stalled mock receiver closes cleanly after timeout with bounded memory; (3) `graphql-transport-ws` receives periodic `Ping` frames.

---

### #11. Compress OPDS XML (`application/xml`, `opensearchdescription+xml`), Raise `SizeAbove` Floor to 1 KB, Enable `axum` HTTP/2 & TCP Keep-Alive
- **Category:** HTTP / Network / Bandwidth / Latency | **Impact:** High | **Effort:** Low | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/server/mod.rs:70-111`
  - `rust/core/src/opds/controller.rs:28-29`
  - `rust/app/Cargo.toml:13`, `rust/app/src/main.rs:53-68`

#### Deep Diagnosis
1. **OPDS Atom XML feeds completely bypass `CompressionLayer`:** `opds/controller.rs:28-29` serves `application/xml;profile=opds-catalog;charset=UTF-8` and `application/opensearchdescription+xml;charset=UTF-8`. Neither MIME type is in `TextContentType` (`server/mod.rs:88-98`)! Repetitive 500 KB–5 MB Atom XML feeds compress **8–12×** with gzip/br — today sent 100% uncompressed to KOReader/Panels/Chunky over WAN!
2. **32-byte compression floor (`SizeAbove::default()`):** Every tiny 40–500 byte JSON mutation/ack pays encoder initialization + framing overhead (often making payloads larger). Raising to `SizeAbove::new(1024)` skips small payloads while compressing real JSON/HTML/JS/CSS/XML.
3. **No HTTP/2 (`axum` `http2` disabled in `app/Cargo.toml:13`):** HTTP/1.1 caps browsers at **6 concurrent TCP connections**, serializing a 60-cover library grid into 10 waves and repeating full `Authorization`/`Cookie` headers on every request (no HPACK).
4. **No TCP keep-alive (`app/src/main.rs:57-59`):** Only `set_nodelay(true)` is set; half-open mobile/NAT sockets linger for OS defaults (~2 hours).

#### Before
```rust
// rust/core/src/server/mod.rs:88-110
mime.eq_ignore_ascii_case("application/json")
    || mime.eq_ignore_ascii_case("application/graphql-response+json")
    || mime.eq_ignore_ascii_case("application/graphql")
    || mime.eq_ignore_ascii_case("application/javascript")
    || mime.eq_ignore_ascii_case("text/html")
    || mime.eq_ignore_ascii_case("text/javascript")
    || mime.eq_ignore_ascii_case("text/css")
    || mime.eq_ignore_ascii_case("image/svg+xml")
    || mime.eq_ignore_ascii_case("text/plain")
...
CompressionLayer::new()
    .quality(CompressionLevel::Fastest)
    .compress_when(SizeAbove::default().and(TextContentType))
```

#### After
```rust
// 1. rust/core/src/server/mod.rs — add OPDS/XML & manifest MIMEs + 1 KB threshold:
mime.eq_ignore_ascii_case("application/json")
    || mime.eq_ignore_ascii_case("application/graphql-response+json")
    || mime.eq_ignore_ascii_case("application/graphql")
    || mime.eq_ignore_ascii_case("application/xml")
    || mime.eq_ignore_ascii_case("application/atom+xml")
    || mime.eq_ignore_ascii_case("application/opensearchdescription+xml")
    || mime.eq_ignore_ascii_case("application/manifest+json")
    || mime.eq_ignore_ascii_case("text/xml")
    || mime.eq_ignore_ascii_case("application/javascript")
    || mime.eq_ignore_ascii_case("text/html")
    || mime.eq_ignore_ascii_case("text/javascript")
    || mime.eq_ignore_ascii_case("text/css")
    || mime.eq_ignore_ascii_case("image/svg+xml")
    || mime.eq_ignore_ascii_case("text/plain")
...
CompressionLayer::new()
    .quality(CompressionLevel::Precise(4)) // verify fast latency vs Fastest on 5 MB GraphQL JSON
    .compress_when(SizeAbove::new(1024).and(TextContentType))

// 2. rust/app/Cargo.toml: `axum = { version = "0.8", features = ["http2"] }`
// 3. rust/app/src/main.rs: enable safe socket2 TCP keep-alive (60s idle / 15s interval) inside `listener.tap_io`.
```
*(Verify `image_response_is_not_compressed_with_accept_encoding_gzip` and `app replay` 554/554 — ADR-032 already allows `content-encoding`/`vary` variance on compressed text/XML responses.)*

#### Benchmark & Verification Harness
Measure wire bytes for a 500-manga OPDS feed with `Accept-Encoding: gzip` (expected: ~1.5 MB → ~140 KB, ~10× reduction) and verify `cargo test --manifest-path rust/core/Cargo.toml image_response_is_not_compressed`.

---

### #12. GraphQL Row Decoding Over-Fetching: Projection Pushdown (Skip 10 MB `description`), Lazy `thumbnail_url`/`genre`/`repo`, `Box<str>`/`Arc<str>` & Move-Out
- **Category:** GraphQL / Memory / Database I/O | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #8`
- **Locations:**
  - `rust/core/src/graphql/types/manga_type.rs:85-172` (`MangaType`: **264 B → 184 B, −30%**)
  - `rust/core/src/graphql/types/chapter_type.rs:27-78` (`ChapterType`: **144 B → 120 B, −17%**)
  - `rust/core/src/graphql/types/extension_type.rs:31-108` (`ExtensionType`: **288 B → 168 B, −42%**)
  - `rust/core/src/graphql/types/source_type.rs:32-101` (`SourceType`: **160 B → 112 B, −30%**)
  - `rust/core/src/graphql/types/update_type.rs:75-110` (`UpdateStatusType::mangas` clones owned `HashMap`)

#### Deep Diagnosis (5,000 Manga / 50,000 Chapters / 1,500 Extensions)
1. **10,000 throwaway `String` allocs + 2.5–10 MB unselected `description` overflow reads + 35k–45k unselected `genre` allocs per library load (`manga_type.rs:121-144`):**
   - `row_opt_string(row, offset + 4)?.map(|_| proxy_thumbnail_url(id))` copies 5,000 full remote URLs out of Turso and immediately drops them just to test `IS NOT NULL`!
   - `row_opt_string(row, offset + 12)?` allocates & drops 5,000 `"ALWAYS_UPDATE"` `String`s just to parse a 1-byte enum!
   - `manga.description` (0.5–2 KB overflow pages) and `manga.genre` (split into `Vec<String>` + ~6 `String`s = **35,000–45,000 allocs**) are always fetched and parsed even when the WebUI library grid only selects `{ id title thumbnailUrl unreadCount }`!
2. **`ExtensionType` (`extension_type.rs:70, 89`):** Clones `store_index_url` into `repo` AND eagerly allocates `icon_url` across all 1,500 extensions even when unselected.
3. **`ChapterType` (`chapter_type.rs:27-78`):** Allocates a separate heap `String` for identical `scanlator` names across 50,000 chapters (~40,000 duplicate allocs) and for ≤24 B `"Chapter N"` names (~42,500 allocs).
4. **`UpdateStatusType::mangas` (`update_type.rs:84, 106`):** Calls `items.get(id).cloned()` on an owned `HashMap<i32, MangaType>` about to be dropped (up to 5,000 deep clones) instead of `items.remove(id)`!
5. Verified in `async-graphql 7.2.1` (`external/string.rs:61-80`): `Box<str>`, `Arc<str>`, and `Vec<&str>` natively implement `OutputType` as GraphQL `String` / `[String!]!` with **zero GraphQL schema change**! *(Do NOT use `async-graphql`'s `smol_str` feature — it registers a distinct `"SmolStr"` scalar.)*

#### Before
```rust
// rust/core/src/graphql/types/manga_type.rs:132-144
let thumbnail_url = row_opt_string(row, offset + 4)?.map(|_| proxy_thumbnail_url(id));
let description = row_opt_string(row, offset + 9)?;
let genre = to_genre_list(row_opt_string(row, offset + 10)?.as_deref());
let update_strategy = row_opt_string(row, offset + 12)?.as_deref().and_then(CoreUpdateStrategy::parse)...;

// rust/core/src/graphql/types/update_type.rs:84
let nodes = self.manga_ids.iter().filter_map(|id| items.get(id).cloned()).collect();
```

#### After
```rust
// 1. Zero-String-alloc SQL projections in MangaType::SELECT_COLUMNS:
//    `manga.thumbnail_url IS NOT NULL` (row_bool -> #[graphql(skip)] has_thumbnail: bool)
//    `CASE manga.update_strategy WHEN 'ONLY_FETCH_ONCE' THEN 1 ELSE 0 END` (row_i32 -> UpdateStrategy)
//    And via `ctx.look_ahead()` in MangaQuery::mangas: substitute `NULL` for `manga.description` / `manga.genre`
//    when not present in the selection set (skips 2.5-10 MB of SQLite overflow-page reads!).

// 2. Lazy zero-clone ComplexObject resolvers + Box<str> fields in MangaType (0 schema change):
#[ComplexObject]
impl MangaType {
    async fn thumbnail_url(&self) -> Option<String> {
        self.has_thumbnail.then(|| proxy_thumbnail_url(self.id))
    }
    async fn genre(&self) -> Vec<&str> {
        self.raw_genre.as_deref().map_or_default(|raw| {
            raw.split(',').map(str::trim).filter(|s| !s.is_empty()).collect()
        })
    }
}
// Same lazy #[ComplexObject] for ExtensionType::repo (&str) & icon_url, plus Box<str>/Arc<str> interned
// scanlators + CompactString name (returned as &str) in ChapterType (~82.5k fewer allocs / 50k chapters).

// 3. Move out of owned HashMap in update_type.rs:84, 106:
let mut items = ctx.data::<DataLoader<MangaDataLoader>>()?.load_many(self.manga_ids.iter().copied()).await.map_err(loader_error)?;
let nodes = self.manga_ids.iter().filter_map(|id| items.remove(id)).collect();
```

#### Benchmark & Verification Harness
Profile a 5,000-manga library GraphQL query (`{ nodes { id title thumbnailUrl unreadCount } }`) with `dhat-rs` before & after (expected: ~50,000+ fewer heap allocations, 2.5–10 MB less DB read I/O) and run `introspection_parity_tests`.

---

### #13. Zero-Alloc `"{}"` Memo Fast Paths (55k+ Rows), No-Clone `serialize_memo_map`, Wire-Identical `BackupChapter` Scalars & `Bytes::from_static`
- **Category:** CPU / Memory / Protobuf | **Impact:** High | **Effort:** Trivial–Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #2, #25`
- **Locations:**
  - `rust/core/src/chapter/model.rs:235-241, 263`, `rust/core/src/manga/model.rs:225-243`, `rust/core/src/library/model.rs:217-223`
  - `rust/core/src/backup/models.rs:117-198`, `rust/core/src/backup/handlers/manga.rs:39-53, 198-220, 688-698`

#### Deep Diagnosis (5,000 Manga / 50,000 Chapters)
1. **55,000+ wasted `serde_json::from_str("{}")` parses on DB reads AND backup restores:** 99.9% of `manga.memo` and `chapter.memo` values are literally `"{}"`. Every row load in `chapter/model.rs:235`, `manga/model.rs:225`, `library/model.rs:217`, and `backup/handlers/manga.rs:39` (`validate_memo_json`) runs the full `serde_json` lexer + allocates an `IndexMap` + `RandomState` + copies `"{}"` to a heap `String` just to pass `.as_str()` to SQL!
2. **`serialize_memo_map` (`manga/model.rs:240-243`) deep-clones the entire `Map`** (`JsonValue::Object(map.clone())`) on every write even when empty!
3. **`BackupChapter` = `216 B` → `176 B` (100% wire-identical!):** `normalize_chapter` (`backup/mod.rs:222-230`) ALREADY clears `0`/`false` on `read`, `bookmark`, `last_page_read`, `date_fetch`, `date_upload`, `source_order`, `last_modified_at`, and `version`. Switching those zero-defaulted fields from proto2 `Option<T>` to plain `bool`/`i32`/`i64` (keeping `chapter_number: Option<f32>` to preserve `-0.0` bits!) produces **byte-for-byte identical protobuf wire bytes** while saving **40 B × 50,000 = 2.0 MB** (6.0 MB during 3-way SyncYomi merge!). Same applies to `BackupManga` (−40 B/manga).
4. **55,000 `b"{}".to_vec()` heap allocations on export + 50,000 `url` clones:** Using `#[prost(bytes = "bytes", optional, tag = "13")]` lets export store `Some(Bytes::from_static(b"{}"))` (0 heap allocs!) and lets decode slice `memo` zero-copy from `Bytes`. Meanwhile `history_max_by_url` (`backup/handlers/manga.rs:688-698`) clones up to 50k history URLs into `HashMap<String, i64>` instead of `HashMap<&str, i64>`, and export line 199 clones `url` even when `!flags.include_history || last_read_at <= 0`!

#### Before
```rust
// rust/core/src/manga/model.rs:225-243 (duplicated in chapter/model.rs & library/model.rs)
pub(crate) fn parse_memo(value: &str) -> Result<Map<String, JsonValue>> {
    match serde_json::from_str::<JsonValue>(value) { ... }
}
pub(crate) fn serialize_memo_map(map: &Map<String, JsonValue>) -> Result<String> {
    serde_json::to_string(&JsonValue::Object(map.clone()))... // clones entire Map!
}
// rust/core/src/backup/handlers/manga.rs:39-53, 688-698
fn validate_memo_json(bytes: Option<&[u8]>) -> Result<String> {
    let Some(raw) = bytes else { return Ok("{}".to_owned()); };
    ...
    let parsed: serde_json::Value = serde_json::from_str(text)?; // 55,000x on restore!
    Ok(text.to_owned())
}
fn history_max_by_url(history: &[BackupHistory]) -> HashMap<String, i64> { ... }
```

#### After
```rust
// 1. Zero-alloc empty-object fast paths:
pub(crate) fn parse_memo(value: &str) -> Result<Map<String, JsonValue>> {
    if value == "{}" {
        return Ok(Map::new());
    }
    match serde_json::from_str::<JsonValue>(value) {
        Ok(JsonValue::Object(map)) => Ok(map),
        Ok(_) => Err(Error::Invalid("memo is not a JSON object".to_owned())),
        Err(error) => Err(Error::Invalid(error.to_string())),
    }
}
pub(crate) fn serialize_memo_map(map: &Map<String, JsonValue>) -> Result<Cow<'static, str>> {
    if map.is_empty() {
        return Ok(Cow::Borrowed("{}"));
    }
    serde_json::to_string(map).map(Cow::Owned).map_err(|e| Error::Invalid(e.to_string()))
}

// 2. Zero-alloc validate_memo_json & borrowed history_max_by_url in backup/handlers/manga.rs:
fn validate_memo_json(bytes: Option<&[u8]>) -> Result<&str> {
    let Some(raw) = bytes else { return Ok("{}"); };
    if raw.is_empty() || raw == b"{}" { return Ok("{}"); }
    let text = std::str::from_utf8(raw).map_err(|e| Error::Invalid(format!("invalid memo utf8: {e}")))?;
    let parsed: serde_json::Value = serde_json::from_str(text)?;
    if !parsed.is_object() { return Err(Error::Invalid("memo must be a JSON object".to_owned())); }
    Ok(text)
}
fn history_max_by_url(history: &[BackupHistory]) -> HashMap<&str, i64> { ... }

// 3. Wire-identical BackupChapter (`sizeof`: 216 B -> 176 B) + `#[prost(bytes = "bytes", optional, tag = "13")]`
//    with `Bytes::from_static(b"{}")` on export (0 heap allocs for 55,000 empty memos!).
```

#### Benchmark & Verification Harness
Verify byte-for-byte protobuf re-encoding parity against the JVM fixture in `cargo test --manifest-path rust/core/Cargo.toml backup`, and time 55,000 `parse_memo("{}")` + `validate_memo_json(Some(b"{}"))` calls (expected: ~15 ms → <0.2 ms, 0 heap allocs).

---

### #14. `manga/` Hot-Path Over-Work: Skip 1,000-Chapter Load+RPC When `fetch_chapters == false`, 1-Pass `get_manga_full`, Browse Diff & `FilterCache`
- **Category:** Database / WASM RPC / Memory | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #17`
- **Locations:**
  - `rust/core/src/manga/manga_ops.rs:42-46, 61-102, 113-116, 169-263, 362-404`
  - `rust/core/src/manga/manga_list.rs:54-89, 157-236`
  - `rust/core/src/manga/search.rs:102-120`

#### Deep Diagnosis
1. **1,000-chapter SQL load + WASM/JVM JSON RPC discarded on details-only fetches (`manga_ops.rs:43, 81-101, 114`):** Both `get_manga(..., online_fetch = true)` and `fetch_manga(...)` pass `fetch_chapters = false` and immediately drop `update.chapters`. Yet `fetch_manga_and_chapters_for_row` unconditionally queries ALL chapters from SQLite (up to 1,000 rows), parses 1,000 `memo` JSONs, and serializes all 1,000 `SChapter`s across the WASM/JVM boundary and back!
2. **4-scan `get_manga_full` + post-write re-`SELECT` + `url_probe` full clone (`manga_ops.rs:45, 169-181, 226-257`):** `get_manga_full` runs 3 separate `COUNT(*)` queries + a 4th `LEFT JOIN` query despite `cu.read = 1`. `update_manga_database` clones all 11 fields (including multi-KB `description`) into `url_probe`, and `get_manga` line 45 immediately re-SELECTs the row it just updated!
3. **3-query / 4-`HashSet` `is_in_included_download_category` (`manga_ops.rs:362-404`):** Loads full `Vec<Category>` structs and allocates 4 `HashSet`s per manga just to compute a `bool`.
4. **Unconditional no-op `UPDATE manga` + full re-`SELECT` on every browse page (`manga_list.rs:71-78, 157-231`):** `update_browsed_manga` executes `UPDATE manga SET ...` on every non-library row even when zero fields changed, and `process_entries` immediately re-`SELECT`s all 20–50 rows it already has in memory!
5. **`source_filter` bypasses `FilterCache` (`manga/search.rs:112`):** Executes `source.filters().await?` (full WASM/JVM RPC) on every single paginated filtered search page!

#### Before
```rust
// rust/core/src/manga/manga_ops.rs:42-46, 81-98
let update = fetch_manga_and_chapters_for_row(conn, &manga_entry, source.as_ref(), true, false).await?;
update_manga_database(conn, &manga_entry, source.as_ref(), &update.manga).await?;
let refreshed = select_manga_row(conn, manga_id).await?; // redundant re-SELECT!
...
let mut rows = conn.query(
    "SELECT url, name, chapter_number, scanlator, date_upload, memo FROM chapter WHERE manga = ? ORDER BY source_order DESC",
    (manga_entry.id,),
).await?; // runs even when fetch_chapters == false!

// rust/core/src/manga/search.rs:110-112
Some(raw) => {
    let schema = source.filters().await?; // WASM/JVM RPC on every search page!
```

#### After
```rust
// 1. Skip chapter load & RPC serialization when !fetch_chapters in manga_ops.rs:81:
let s_chapters = if fetch_chapters {
    load_s_chapters_for_manga(conn, manga_entry.id).await?
} else {
    Vec::new()
};
// Return updated MangaRow directly from update_manga_database (eliminating get_manga line 45 re-SELECT).
// Collapse get_manga_full's 3 COUNT(*) scans into 1 conditional aggregate + INNER JOIN for last_read.
// Replace is_in_included_download_category's 3 queries + 4 HashSets with 1 lightweight (id, include_in_download, is_default) SQL query.

// 2. In manga_list.rs: diff fields before `update_browsed_manga`, use prepared INSERT/UPDATE, and build
//    `Vec<MangaData>` directly from the in-memory rows (skipping process_entries's re-SELECT!).

// 3. Cache `source.filters()` schema per `source_id` in SourceRegistry (invalidated on set_preference / extension reload)
//    so manga/search.rs::source_filter pays 0 extra WASM/JVM RPCs across paginated searches.
```

#### Benchmark & Verification Harness
Time `fetch_manga` on a 1,000-chapter manga with a mock/WASM source (expected: 0 chapter rows read & 0 `SChapter`s serialized), and count SQL queries on a 30-entry `process_entries` browse call (expected: ~60+ → ≤3).

---

### #15. Bucketed Parameterized `IN (?1..)` Replacing 30 KB Literal SQL Across 25+ DataLoaders
- **Category:** Database / SQL Compilation / Memory | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #11, #26`
- **Locations:**
  - `rust/core/src/graphql/in_ids.rs:5-33`
  - 25+ call sites across `rust/core/src/graphql/loaders/*.rs` & `graphql/api_*/*_mutation.rs`

#### Deep Diagnosis (5,000 Manga / 50,000 Chapters)
1. **Complete statement-cache defeat + 30 KB SQL re-compilation:** Every GraphQL DataLoader batch formats literal integers directly into the SQL string (`chapter.manga IN (1, 2, ..., 5000)` ≈ 30 KB!). Every batch of distinct IDs forces Turso to lex, parse, analyze, and compile a brand-new SQL bytecode program from scratch, making prepared-statement caching (#11) impossible!
2. **11 `String` reallocations + redundant SipHash `HashSet`:** `out` starts at ~18 bytes and reallocates repeatedly up to 32 KB; `HashSet::with_capacity(5000)` SipHashes 5,000 integers even though `async-graphql::DataLoader` already deduplicates `keys` before calling `Loader::load`.

#### Before
```rust
// rust/core/src/graphql/in_ids.rs:5-23
fn in_numeric_ids<T: Copy + Eq + Hash + Display>(column: &str, ids: &[T]) -> String {
    if ids.is_empty() { return "0 = 1".to_owned(); }
    let mut seen = HashSet::with_capacity(ids.len());
    let mut out = format!("{column} IN (");
    for &id in ids {
        if seen.insert(id) { ... let _ = write!(out, "{id}"); }
    }
    out.push(')');
    out
}
```

#### After
```rust
// Power-of-2 bucketed parameterized IN (?1, ..., ?K) padded with chunk[0]:
// Only 6 distinct prepared SQL strings per DataLoader cover EVERY batch size up to 512 with 100% cache hit rate!
pub const IN_BUCKETS: [usize; 6] = [1, 4, 16, 64, 256, 512];

pub fn bucket_len(n: usize) -> usize {
    IN_BUCKETS.into_iter().find(|&b| b >= n).unwrap_or(512)
}

pub fn padded_in_placeholders(start_idx: usize, bucket: usize) -> String {
    let mut out = String::with_capacity(bucket * 5);
    for i in 0..bucket {
        if i > 0 { out.push(','); }
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("?{}", start_idx + i));
    }
    out
}

pub fn padded_chunk_params(chunk: &[i32], bucket: usize) -> Vec<turso::Value> {
    let pad = i64::from(chunk[0]);
    let mut params = Vec::with_capacity(bucket);
    params.extend(chunk.iter().map(|&id| turso::Value::Integer(i64::from(id))));
    params.resize(bucket, turso::Value::Integer(pad));
    params
}
// For remaining literal callers: preallocate `String::with_capacity(column.len() + 6 + ids.len() * 8)` and
// provide `in_unique_i32_ids` (no HashSet) for already-deduplicated DataLoader keys.
```

#### Benchmark & Verification Harness
Run 100 consecutive DataLoader batches of varying sizes (17, 43, 129, 500 IDs) against a pooled connection with a statement cache and verify **≤ 6 total `conn.prepare()` calls** across all 100 batches.

---

### #16. Covering Index Counts (Eliminate Redundant FK Joins to `manga`/`category`) & Skip Wasted Default-Category Query
- **Category:** Database / Query Planner | **Impact:** High | **Effort:** Low | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/graphql/api_manga/manga_query.rs:388-417` (`exists_user_category`)
  - `rust/core/src/graphql/loaders/category_data_loader.rs:125-128` (`CategoryCountForMangaDataLoader`)
  - `rust/core/src/graphql/loaders/manga_data_loader.rs:103-135, 173-199` (`MangaForCategoryDataLoader`, `MangaCountForCategoryDataLoader`)

#### Deep Diagnosis (5,000 Manga / 50,000 Chapters)
1. **15,000 redundant PK table lookups per category view:** Because `categorymanga.category REFERENCES category(id) ON DELETE CASCADE`, `categorymanga.manga REFERENCES manga(id) ON DELETE CASCADE`, `PRAGMA foreign_keys = ON`, and `categorymanga.user_id == category.user_id`:
   - `exists_user_category` joins `category` (5,000 PK lookups) just to filter `category.id` instead of filtering `categorymanga.category` directly!
   - `CategoryCountForMangaDataLoader` joins `category` just to `COUNT(categorymanga.id)`!
   - `MangaCountForCategoryDataLoader` joins `manga` (5,000 PK lookups!) just to `COUNT(manga.id)` — when `COUNT(*)` on `categorymanga` is a **100% index-only covering scan** on `UNIQUE (user_id, category, manga)`!
2. **Wasted 2nd query on Default category (`manga_data_loader.rs:121, 191`):** When `keys == &[default_id]`, both loaders run the Default-category query AND THEN still query `categorymanga WHERE category IN (0)` even though Default category never has `categorymanga` rows.

#### Before
```rust
// rust/core/src/graphql/loaders/manga_data_loader.rs:192-194
"SELECT categorymanga.category, COUNT(manga.id) FROM categorymanga \
 INNER JOIN manga ON categorymanga.manga = manga.id \
 WHERE {in_clause} AND categorymanga.user_id = ? GROUP BY categorymanga.category"
// rust/core/src/graphql/api_manga/manga_query.rs:412-415
"{keyword} (SELECT 1 FROM categorymanga INNER JOIN category ON categorymanga.category = category.id \
 WHERE categorymanga.manga = manga.id AND categorymanga.user_id = ?{category_sql})"
```

#### After
```sql
-- Covering index for exists_user_category & CategoryCountForManga:
CREATE INDEX IF NOT EXISTS idx_categorymanga_user_manga_cat ON categorymanga (user_id, manga, category);
```
```rust
// 1. MangaCountForCategoryDataLoader — 100% covering index count (0 manga table touches!):
"SELECT categorymanga.category, COUNT(*) FROM categorymanga WHERE {in_clause} AND categorymanga.user_id = ? GROUP BY categorymanga.category"
// 2. CategoryCountForMangaDataLoader — 100% covering index count (0 category table touches!):
"SELECT categorymanga.manga, COUNT(*) FROM categorymanga WHERE {in_clause} AND categorymanga.user_id = ? GROUP BY categorymanga.manga"
// 3. exists_user_category — filter `categorymanga.category` directly without joining `category`.
// 4. Filter `default_id` out of `keys` before running the `categorymanga` query; skip query if empty!
```

#### Benchmark & Verification Harness
Verify `EXPLAIN QUERY PLAN` reports `COVERING INDEX` for both count loaders and `exists_user_category`; run `cargo test --manifest-path rust/core/Cargo.toml graphql::api_category graphql::api_manga`.

---

### #17. SyncYomi Pipeline Carryovers: Unconditional 50k-Chapter Clone in `ensure_not_empty`, Gzip-Then-Gunzip, Encode-and-Discard `decode_remote` & `java_long`
- **Category:** Memory / CPU / Algorithm | **Impact:** High | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #22`
- **Locations:**
  - `rust/core/src/syncyomi/body.rs:8-25`
  - `rust/core/src/syncyomi/protocol.rs:250-256`
  - `rust/core/src/syncyomi/kotlin.rs:29-65`

#### Deep Diagnosis (5,000 Manga / 50,000 Chapters)
1. **Unconditional 50k-chapter deep clone thrown away (`syncyomi/body.rs:18-25`):** `ensure_not_empty` executes `let mut meta = backup.clone(); meta.backup_manga.clear();` **BEFORE** checking `if backup.backup_manga.is_empty()`. On every single non-empty SyncYomi push (99.99% of syncs), it deep-clones 5,000 manga + 50,000 chapters (tens of MB) and immediately drops the clone!
2. **Gzip-then-immediately-gunzip (`syncyomi/body.rs:8-16`):** When `gzip == false`, `request_body` calls `backup::encode(backup)` (deep-clone + normalize + protobuf encode + full `GzEncoder` compression) and immediately passes the bytes into `GzDecoder` to decompress them back — instead of calling `backup::encode_raw(backup)`!
3. **Full clone + protobuf encode + multi-MB gzip discarded on every pull/merge (`syncyomi/protocol.rs:250-256`):** `decode_remote` calls `backup::encode(&backup)?` solely to trigger `backup.validate()?`, throwing away megabytes of compressed protobuf bytes on every SyncYomi response!
4. **`syncyomi/kotlin.rs:29-65`:** `java_long` allocates `Vec<u16>` on every `X-Sync-Cursor` header and calls `unicode_properties::general_category` up to 10× per digit walking backwards (`while start > 0 && is_decimal(start - 1)`).

#### Before
```rust
// rust/core/src/syncyomi/body.rs:8-25
pub fn request_body(backup: &Backup, gzip: bool) -> Result<Vec<u8>, Error> {
    let encoded = backup::encode(backup)?;
    if gzip { return Ok(encoded); }
    let mut raw = Vec::new();
    GzDecoder::new(encoded.as_slice()).read_to_end(&mut raw)?;
    Ok(raw)
}
pub fn ensure_not_empty(backup: &Backup) -> Result<(), Error> {
    let mut meta = backup.clone();
    meta.backup_manga.clear();
    if backup.backup_manga.is_empty() && request_body(&meta, false)?.is_empty() {
        return Err(Error::EmptyBackup);
    }
    Ok(())
}
// rust/core/src/syncyomi/protocol.rs:250-256
fn decode_remote(bytes: &[u8]) -> Result<Backup, Error> {
    let backup = Backup::decode(bytes)...?;
    backup::encode(&backup)...?; // clones + encodes + gzips 50k chapters & discards!
    Ok(backup)
}
```

#### After
```rust
// rust/core/src/syncyomi/body.rs
pub fn request_body(backup: &Backup, gzip: bool) -> Result<Vec<u8>, Error> {
    if gzip { Ok(backup::encode(backup)?) } else { Ok(backup::encode_raw(backup)?) }
}
pub fn ensure_not_empty(backup: &Backup) -> Result<(), Error> {
    if !backup.backup_manga.is_empty() {
        return Ok(());
    }
    if backup::encode_raw(backup)?.is_empty() {
        return Err(Error::EmptyBackup);
    }
    Ok(())
}
// rust/core/src/syncyomi/protocol.rs
fn decode_remote(bytes: &[u8]) -> Result<Backup, Error> {
    let backup = Backup::decode(bytes)
        .map_err(|e| Error::Content(format!("Bad content responded from server: {e}")))?;
    backup.validate()
        .map_err(|e| Error::Content(format!("Bad content responded from server: {e}")))?;
    Ok(backup)
}
// rust/core/src/syncyomi/kotlin.rs: fast-path `if text.is_ascii() { return text.parse::<i64>().ok(); }`
// + streaming UTF-16 binary-search fallback for non-ASCII BMP decimal digits.
```

#### Benchmark & Verification Harness
Time `ensure_not_empty` + `request_body(..., false)` + `decode_remote` on a 1,000-manga / 50,000-chapter `Backup` (expected: `ensure_not_empty` drops from ~15 ms → 1 ns; `decode_remote` drops from ~80 ms → <5 ms). Run `cargo test --manifest-path rust/core/Cargo.toml syncyomi`.

---

### #18. Deeper `util/chapter.rs` Matching Engine: Zero-Alloc UTF-8 `remove_unwanted`, `Cow` Whitespace Filter & Single-Pass Number Scan
- **Category:** Algorithm / Memory / CPU | **Impact:** High | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #10`
- **Locations:** `rust/core/src/util/chapter.rs:169-293, 334-367`

#### Deep Diagnosis
Pass 1 (`#10`) flagged `kotlin_lowercase` and `check_for_decimal`, but the core matching engine has **three deeper algorithmic wastes**:
1. **`remove_unwanted` NEVER needs UTF-16 (`Vec<u16>` + `String::from_utf16_lossy`) — not even for non-ASCII!**
   - Proof of 100% UTF-8 equivalence:
     - `is_word_unit` matches only ASCII (`b'_' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z'`, all `< 0x80`). UTF-8 continuation/lead bytes (`>= 0x80`) can never alias ASCII, so `i == 0 || !is_word_byte(bytes[i - 1])` is mathematically identical to UTF-16!
     - All 7 keywords (`v`, `ver`, `vol`, `version`, `volume`, `season`, `s`) start **only with `b'v'` or `b's'`** — yet `unwanted_at` currently tests all 7 keywords at every word-boundary byte (7× wasted probes at every non-`v`/`s` position!).
     - The optional `[^a-z]` single UTF-16 code unit before `\d+`: if `c = s[p..].chars().next()?` has `c.len_utf16() == 1`, advance `p += c.len_utf8()`; if `c.len_utf16() == 2` (surrogate pair), the 2nd UTF-16 unit is a low surrogate (never a digit), so it never matches.
   - Returning `Cow<'_, str>` eliminates **all 3 heap allocations** whenever no volume/season tag matches!
2. **`remove_unwanted_whitespace` unconditionally allocates a `String` and UTF-8 decodes char-by-char** even though 99% of chapters contain no `extra`/`special`/`omake` — scan ASCII bytes and return `Cow::Borrowed(s)` on no-match.
3. **Double full-string number scan (`number_count` + `first_number`):** On the 90%+ single-number common case (`"Chapter 1042"`), `parse_chapter_number` scans the entire string in `number_count`, learns `count == 1`, and scans it **a second time** in `first_number`!

#### Before
```rust
// rust/core/src/util/chapter.rs:265-293, 344-366
fn remove_unwanted(s: &str) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut out: Vec<u16> = Vec::with_capacity(units.len());
    ...
    String::from_utf16_lossy(&out)
}
let clean = remove_unwanted_whitespace(&trimmed);
let count = number_count(&clean);
if count == 0 { return chapter_number.unwrap_or(-1.0); }
if count > 1 { let name = remove_unwanted(&clean); ... }
match first_number(&clean) { ... }
```

#### After
```rust
fn unwanted_at_utf8(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let candidates: &[&[u8]] = match bytes[start] {
        b'v' => &[b"v", b"ver", b"vol", b"version", b"volume"],
        b's' => &[b"season", b"s"],
        _ => return None,
    };
    let tail = &bytes[start..];
    for kw in candidates {
        if !tail.starts_with(kw) { continue; }
        let mut p = start + kw.len();
        let &first = bytes.get(p)?;
        if !first.is_ascii_digit() {
            if first.is_ascii_lowercase() { continue; }
            if first < 0x80 {
                p += 1;
            } else {
                let c = s[p..].chars().next()?;
                if c.len_utf16() != 1 { continue; }
                p += c.len_utf8();
            }
            if !bytes.get(p).is_some_and(u8::is_ascii_digit) { continue; }
        }
        while bytes.get(p).is_some_and(u8::is_ascii_digit) { p += 1; }
        return Some(p);
    }
    None
}

fn first_and_has_second(s: &str) -> (Option<NumberMatch<'_>>, bool) {
    let bytes = s.as_bytes();
    let (mut i, mut first) = (0, None);
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && let Some(found) = number_at(s, i) {
            if first.is_some() { return (first, true); }
            i = found.end;
            first = Some(found);
            continue;
        }
        i += 1;
    }
    (first, false)
}
```

#### Benchmark & Verification Harness
Prove 100% bit-exact parity against all 400+ JVM-generated cases via `cargo test --manifest-path rust/core/Cargo.toml util::generated_tests` and benchmark 50,000 chapter titles (including `"Vol. 12 Ch. 104.5"` and CJK/emoji titles).

---

## Tier 3 — Algorithmic Polish, Compact Representations & Engine Maintenance (Items #19–#26)

### #19. OPDS RFC 4647 Locale Engine (Replace 2D DP `Vec<Vec<bool>>` & Inner-Loop `language_tag()`), Move-by-Value `FeedBuilder` & Genre Count
- **Category:** Algorithm / Memory | **Impact:** High (for OPDS) | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #15, #20`
- **Locations:**
  - `rust/core/src/opds/locale.rs:180-209, 396-563`
  - `rust/core/src/opds/builder/{internal.rs:79-144,191-247, facet.rs:103-197, entry.rs:138,394, prefetch.rs:19-47}`
  - `rust/core/src/opds/repository/navigation.rs:227-236`, `rust/core/src/opds/strings.rs:36-41`

#### Deep Diagnosis
1. **~1,000–1,700 heap allocations per `Accept-Language` lookup (`opds/locale.rs:487-561`):** `wildcard_match` allocates two `Vec<char>`s AND a 2D `Vec<Vec<bool>>` DP matrix on every comparison of two short ASCII BCP-47 tags even when `pattern` has zero `*` wildcards! Worse, `lookup()` recomputes `locale.language_tag().to_lowercase()` (allocating `Vec<String>` + clones + `.join("-")` + `.to_lowercase()`) inside the triple-nested inner loop, `truncate_range` allocates a new `String` per truncation step, and `GRANDFATHERED`/`SINGLE_EQUIVALENTS`/`MULTI_EQUIVALENTS` are sorted arrays scanned linearly!
2. **Full-feed deep clone (`opds/builder/internal.rs:191-247`):** `FeedBuilder::build(&self)` takes `&self` and clones `self.entries`, `self.links`, `self.facets`, and `self.spec.title`, then every caller drops `builder` immediately!
3. **Facet URL allocation storm (`facet.rs:103-197`, `entry.rs:138, 394`):** Generating ~110 library facets clones `OpdsMangaFilter` ~110× and recomputes `ctx.locale.language_tag()` on every facet & entry (~1,300 heap allocs/feed).
4. **30,000 wasted `String` allocs in `get_genres` (`navigation.rs:227-236`):** Calls `counts.entry(name.to_owned())` for all 5,000 × 6 genre tokens when only ~50 unique genres exist!
5. **100× mutex + `retain` sweep in `prefetch.rs:19-35`** & 3-pass `.replace('&').replace('<').replace('>')` in `opds/strings.rs:36-41`.

#### Before
```rust
// rust/core/src/opds/locale.rs:487-491, 551-556
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let mut table = vec![vec![false; text.len() + 1]; pattern.len() + 1];
    ...
}
for locale in locales {
    let tag = locale.language_tag().to_lowercase(); // inner loop x 17 x depth x ranges!
    if wildcard_match(&candidate, &tag) && !vetoed(zero, &tag) { return Ok(Some(locale.clone())); }
}
// rust/core/src/opds/repository/navigation.rs:229-231
for name in value.split(',').map(str::trim).filter(|name| !name.is_empty()) {
    *counts.entry(name.to_owned()).or_default() += 1; // 30,000 String allocs!
}
```

#### After
```rust
// 1. O(P + T) time, O(1) space, ZERO heap allocs wildcard matcher + &str truncate_range:
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.as_bytes(), text.as_bytes());
    if !p.contains(&b'*') { return p == t; }
    let (mut pi, mut ti, mut star_p, mut star_t) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi); pi += 1; star_t = ti;
        } else if pi < p.len() && p[pi] == t[ti] {
            pi += 1; ti += 1;
        } else if let Some(sp) = star_p && t[star_t].is_ascii_alphanumeric() {
            star_t += 1; ti = star_t; pi = sp + 1;
        } else { return false; }
    }
    while pi < p.len() && p[pi] == b'*' { pi += 1; }
    pi == p.len()
}
// Precompute lowercased tags once alongside Localization::supported_locales, binary-search sorted tables,
// take `self` by value in `FeedBuilder::build(mut self, ...)`, cache `lang_tag: String` once in EntryCtx/FacetCtx,
// and in navigation.rs::get_genres:
if let Some(count) = counts.get_mut(name) { *count += 1; } else { counts.insert(name.to_owned(), 1); }
```

#### Benchmark & Verification Harness
Benchmark `opds::locale::lookup("fr-CA, en-US;q=0.8, ja;q=0.5", &supported)` (expected: ~1,700 allocs → ~5, >30× faster) and `cargo test --manifest-path rust/core/Cargo.toml opds`.

---

### #20. Tracker Parallel 2-RTT HTTP (`MangaBaka`, `MangaUpdates`, `Shikimori`), Cached Kitsu Algolia Key, Zero-Alloc `to_int`/`index_to_score`, MAL Search & `logout`
- **Category:** HTTP / Algorithm / Memory | **Impact:** High (for Trackers) | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #22, #27, #28`
- **Locations:**
  - `rust/core/src/track/{mangabaka.rs:198-231,496-564,603-611,801-832,981-990,1080-1088, mangaupdates.rs:275-283,355-366,398-405,473-485, shikimori.rs:197-206,377-387,555-561, kitsu.rs:284-292}`
  - `rust/core/src/track/{num.rs:86-104, myanimelist.rs:208-226,696-702, anilist.rs:255-327,570-580, bangumi.rs:547-553}`

#### Deep Diagnosis
1. **Sequential independent 2-RTT HTTPS calls (2× latency):** `MangaBaka::find_lib_manga`, `Shikimori::find_lib_manga`, `MangaUpdates::series_list_item`, and `MangaUpdates::update_series_list_item` await two independent HTTPS calls sequentially (~400–800 ms instead of ~200–400 ms).
2. **Uncached Kitsu Algolia search key (`kitsu.rs:284-292`):** Fetches `kitsu.app/api/edge/algolia-keys/media/` on EVERY search instead of caching `(String, Instant)` with 1h TTL + 403 retry.
3. **`track/num.rs:103` (`to_int`) heap-formats & parses a `String`:** After already clamping to `i32::MIN..=i32::MAX`, calls `format!("{}", value.trunc()).parse::<i32>()` on every tracker score/status conversion!
4. **`index_to_score` allocates 92–101 `String`s to do 1-line arithmetic (`mangabaka.rs:981`, `mangaupdates.rs:473`).**
5. **`MyAnimeList::contains_ignore_case` (`myanimelist.rs:208-220`):** Allocates two `Vec<char>`s per title across a user's entire 250–2,000-manga MAL list on `my:` search with no ASCII byte fast path.
6. **`MangaBaka::choose_best_title` (`mangabaka.rs:198-231`):** 7 full scans of `self.titles` instead of 1 pass; `anilist.rs:255-327` re-JSON-escapes 50-line static GraphQL queries on every request; `anilist`/`mangabaka`/`mangaupdates`/`shikimori` clone owned DTOs (`&manga` → `to_track_search`) before dropping them; 4 trackers flush `SharedPrefs` XML to disk **twice** on `logout()`!

#### Before
```rust
// rust/core/src/track/shikimori.rs:377-386 (same sequential 2-RTT in mangabaka.rs:801 & mangaupdates.rs:355)
let manga_body = self.http.execute_success(&manga_req).await?;
let manga = parse_manga(&manga_body)?;
let rates_body = self.http.execute_success(&rates_req).await?;

// rust/core/src/track/num.rs:103
format!("{}", value.trunc()).parse::<i32>().unwrap_or(0)

// rust/core/src/track/mangabaka.rs:981-990
let scores = self.score_list(user_id)?; // allocates up to 101 heap Strings!
scores.get(idx)?.parse::<f64>()
```

#### After
```rust
// 1. Parallel 2-RTT tracker fetches via tokio::try_join!:
let (manga_body, rates_body) = tokio::try_join!(
    self.http.execute_success(&manga_req),
    self.http.execute_success(&rates_req),
)?;
// 2. Kitsu Algolia key cache: `RwLock<Option<(String, Instant)>>` (1h TTL + refresh once on 403).
// 3. track/num.rs::to_int (already clamped to i32::MIN..=i32::MAX):
#[expect(clippy::cast_possible_truncation)]
value as i32
// 4. O(1) zero-alloc index_to_score:
//    MangaBaka: `Ok(f64::from(index * step))` after bounds check `0..=100/step`
//    MangaUpdates: `match index { 0 => Ok(0.0), 1..=91 => Ok(f64::from(index + 9) / 10.0), _ => Err(...) }`
// 5. Zero-alloc ASCII fast path in myanimelist.rs::contains_ignore_case:
if haystack.is_ascii() && needle.is_ascii() {
    return haystack.as_bytes().windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle.as_bytes()));
}
// 6. Single-pass choose_best_title, LazyLock pre-escaped AniList queries, move-by-value `into_track_search(self)`,
//    and remove duplicate `set_track_token(..., None)` write in all 4 `logout()` methods.
```

#### Benchmark & Verification Harness
Run `cargo test --manifest-path rust/core/Cargo.toml track` and benchmark `Shikimori::find_lib_manga` / `MangaBaka::find_lib_manga` against a local 50 ms-latency mock server (expected: ~100 ms → ~50 ms).

---

### #21. Streaming EPUB Extraction (No 200-Page XHTML / `content.opf` DOM), Zero-Alloc `parse_java_date` & `&[u8]` + `u32` Bitmask `ComicInfo`
- **Category:** Algorithm / Memory / I/O | **Impact:** High (for Local EPUB/ComicInfo) | **Effort:** Low–Medium | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #28`
- **Locations:**
  - `rust/core/src/storage/epub.rs:10-52, 78-150`
  - `rust/core/src/storage/metadata/epub.rs:18-54, 102-176`
  - `rust/core/src/storage/metadata/comic_info.rs:113-180`

#### Deep Diagnosis
1. **200+ full DOM trees per EPUB (`storage/epub.rs:109-123`, `storage/metadata/epub.rs:23-46`):** `get_images_from_pages` builds a full `markup::Element` DOM for every XHTML page just to extract `<img src="...">`; `fill_manga_metadata`/`fill_chapter_metadata` parse the entire 600–1,000-element `content.opf` manifest/spine into a DOM just to read 2–4 `<dc:*>` tags inside `<metadata>` at the top of the file! `read_entry` uses `Vec::new()` instead of `Vec::with_capacity(entry.size())`; `EpubFile::path_separator` is a heap `String` for `"/"`/`"\\"`.
2. **`parse_java_date` (`storage/metadata/epub.rs:102-176`):** Allocates 2–3 heap `String`s (`chars.collect()`, `to_ascii_lowercase()`) instead of `&[u8]` slicing.
3. **`parse_comic_info` (`storage/metadata/comic_info.rs:113-180`):** Allocates a heap `String` via `local_name()` on **every XML tag** (even though `quick_xml`'s `start.local_name()` already borrows `&[u8]` zero-copy!), and tracks 19 duplicate-field checks in a heap `Vec<Field>` via $O(F)$ `.contains()` instead of a stack `u32` bitmask!

#### Before
```rust
// rust/core/src/storage/epub.rs:109-123
for page in pages {
    let bytes = self.read_entry(&entry_path)?.unwrap_or_default();
    let roots = markup::parse(&bytes); // full DOM tree x 200 XHTML pages!
    markup::for_each(&roots, &mut |el| { if el.name == "img" { ... } });
}
// rust/core/src/storage/metadata/comic_info.rs:113-152
fn local_name(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).rsplit(':').next().unwrap_or_default().to_owned()
}
let mut seen: Vec<Field> = Vec::new();
let name = local_name(start.name().as_ref()); // heap String per XML tag!
```

#### After
```rust
// 1. Stream quick_xml::Reader directly on each XHTML page (0 DOM nodes!) and break immediately on `</metadata>`
//    in fill_manga_metadata / fill_chapter_metadata (skips parsing 95% of content.opf!).
//    Use `path_separator: &'static str` and `Vec::with_capacity(entry.size())` in read_entry.

// 2. Zero-alloc &[u8] tag match + stack u32 bitmask in comic_info.rs:
impl Field {
    const fn bit(self) -> u32 { 1u32 << (self as u32) }
    fn from_local_bytes(name: &[u8], ns: &ResolveResult<'_>) -> Option<Self> {
        let unbound = matches!(ns, ResolveResult::Unbound);
        let tachiyomi = matches!(ns, ResolveResult::Bound(v) if v.0 == TACHIYOMI_NAMESPACE);
        match name {
            b"Title" if unbound => Some(Self::Title),
            b"Series" if unbound => Some(Self::Series),
            // ... remaining 17 variants on &[u8] (0 String allocs!)
            _ => None,
        }
    }
}
// Duplicate check: `if seen_mask & field.bit() != 0 { return Err(Error::DuplicateChild); } seen_mask |= field.bit();`
// And zero-alloc &[u8] cursor in storage/metadata/epub.rs::parse_java_date!
```

#### Benchmark & Verification Harness
Benchmark `EpubFile::get_images_from_pages` + `fill_manga_metadata` on a 200-page EPUB and 10,000 `parse_comic_info` calls; verify `cargo test --manifest-path rust/core/Cargo.toml storage local`.

---

### #22. Box Oversized `Error` Enums (`turso::Error` 48 B, `HoconError` 72 B, `ZipError` 32 B/align-16) & `ExtensionInfo`/`TrackSearch` Compact Layout
- **Category:** Memory Layout / `Result` Stack Bloat | **Impact:** Medium–High | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #22, #26`
- **Locations:**
  - 15 module `Error` enums: `graphql/errors.rs:11-18` (56 B), `update/mod.rs:25-33` (64–72 B), `download/mod.rs:21-32` (64–72 B), `backup/mod.rs:31-39` (56–64 B), `chapter/mod.rs:42-49` (56–64 B), `config/mod.rs:24-29` (80 B), `local/mod.rs:24-33` (64 B, align 16), `storage/mod.rs:12-22` (48 B, align 16), `manga/mod.rs`, `pages/mod.rs`, `library/mod.rs`, `extension/mod.rs`, `user/mod.rs`, `opds/error.rs`, `syncyomi/mod.rs`
  - `rust/core/src/extension/model.rs:50-73` (`ExtensionInfo`: 256 B, 10–11 heap allocs/ext), `rust/core/src/track/model.rs:62-84` (`TrackSearch`: 296 B), `rust/core/src/download/model.rs:35-45, 148-157` (`DownloadChapter`: 456 B)

#### Deep Diagnosis & Byte-Size Math
1. **3-level unboxed `Error` nesting inflates every `Result<i32/bool, Error>` to `56–80 B`:** `turso::Error` is **48 B**, `hocon::HoconError` is **72 B**, and `zip::ZipError` is **32 B (align 16)**. Every hot row extractor (`row_i32`, `row_bool`, `row_f32`) returns a **56 B** `Result` via hidden stack pointer instead of registers, and every `async fn` carries a **56–80 B** error slot across `.await` points! *(Note: `reqwest::Error` and `prost::DecodeError` are already 8 B boxed — leave them as-is.)*
2. **`ExtensionInfo` (~16,500 heap allocs per 1,500-ext refresh):** Clones `store_index_url` 1,500×, heap-allocates tiny strings (`extension_lib`, `version_name`, `lang`) 6,000×, and allocates a heap `Vec<ExtensionSource>` of length 1 for 95%+ of extensions! Switching to `Arc<str>` + `CompactString` + `SmallVec<[ExtensionSource; 1]>` eliminates **~7,500–9,000 allocs** per store refresh.
3. **`TrackSearch` (`CompactString` + `SmallVec<[CompactString; 2]>` for `authors`/`artists`)** & **`DownloadChapter` (456 B → box `chapter`/`manga`)**.

#### Before
```rust
// rust/core/src/graphql/errors.rs:11-18 — sizeof::<Error>() == 56 B!
pub enum Error {
    Db(turso::Error),                                     // 48 B unboxed!
    IntConversion(TryFromIntError),
    ExpectedIntegerOrNull { col: usize, got: SqlValue },  // 40 B unboxed!
    // ...
}
// rust/core/src/extension/model.rs:60-73
pub struct ExtensionInfo {
    pub store_index_url: String,         // cloned 1,500x!
    pub extension_lib: String,           // "1.4"
    pub version_name: String,            // "1.4.23"
    pub lang: String,                    // "en"
    pub sources: Vec<ExtensionSource>,   // len == 1 for 95%+!
    // ...
}
```

#### After
```rust
// 1. Thin 8-byte Error wrapper (sizeof::<Result<i32, Error>>() drops 56 B -> 16 B, fits in 2 registers!):
#[derive(Debug)]
pub struct Error(Box<ErrorKind>);
// (Or box the heavy variants directly: `Db(Box<turso::Error>)`, `Hocon(Box<HoconError>)`, `Zip(Box<ZipError>)`.)

// 2. Compact ExtensionInfo (-7,500 to -9,000 heap allocs per 1,500-extension store refresh):
pub struct ExtensionInfo {
    pub store_index_url: Arc<str>,
    pub name: Box<str>,
    pub pkg_name: Box<str>,
    pub apk_url: Box<str>,
    pub jar_url: Option<Box<str>>,
    pub icon_url: Box<str>,
    pub extension_lib: CompactString,
    pub version_code: i64,
    pub version_name: CompactString,
    pub lang: CompactString,
    pub content_warning: ContentWarning,
    pub sources: SmallVec<[ExtensionSource; 1]>,
}
```

#### Benchmark & Verification Harness
Add compile-time `const _: () = assert!(std::mem::size_of::<graphql::Error>() <= 16);` checks across all 15 modules and verify `cargo test --manifest-path rust/core/Cargo.toml`.

---

### #23. GraphQL Filter & Cursor SQL (`UPPER()` Before ASCII `LIKE`, Seekable Keyset `OR`), `limit_depth` + AST Cache, `&'static` Guard & Byte `Duration`
- **Category:** Database / GraphQL / Security | **Impact:** Medium–High | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #1`
- **Locations:**
  - `rust/core/src/graphql/filter.rs:511, 710-721, 786-797, 849-906, 919`
  - `rust/core/src/graphql/order_by.rs:134-157`
  - `rust/core/src/graphql/schema.rs:54-85`, `rust/core/src/graphql/directives/require_permissions.rs:16-36` (22 `vec![...]` sites)
  - `rust/core/src/graphql/duration.rs:78-104, 168-312, 418-450`
  - `rust/core/src/graphql/api_user/user_mutation.rs:204, 261`

#### Deep Diagnosis
1. **Redundant `UPPER(col)` before `LIKE` (`filter.rs:712, 788`):** Per `turso.md` trap 4, SQLite/Turso's `LIKE` is **already ASCII case-insensitive** and `UPPER()` only folds ASCII — so `UPPER(col) LIKE ?` allocates an uppercased copy of every scanned row (10 MB across 5k descriptions) for zero benefit on ASCII patterns AND blocks `COLLATE NOCASE` prefix index scans! Plus `filter.rs:850, 919` allocates `format!("UPPER({column})")` even when all 12 insensitive fields are `None`.
2. **Non-seekable keyset cursor `OR` (`order_by.rs:141, 154`):** `((col > ?) OR (col = ? AND id > ?))` prevents single B-tree range seek; rewriting to `({col} >= ? AND ({col} > ? OR {id_col} > ?))` guarantees a single range seek starting at `col >= ?` in every SQLite/Turso version!
3. **No `limit_depth` / parsed-AST cache (`schema.rs:54-60`):** Cyclic `MangaType -> chapters -> manga` allows exponential DoS; WebUI sends identical ~5 KB queries hundreds of times per session, re-parsing the GraphQL AST every time.
4. **22 `RequirePermissions::new(vec![...])` guards allocate a heap `Vec` on every field execution**, and `graphql/duration.rs` collects ASCII duration strings into `Vec<char>` twice + 4 temporary `String`s!

#### Before
```rust
// rust/core/src/graphql/order_by.rs:140-143
sql: format!("(({column} > ?) OR ({column} = ? AND {id_column} > ?))"),
// rust/core/src/graphql/directives/require_permissions.rs:17-19
pub struct RequirePermissions { pub permission: Vec<UserPermission> } // heap Vec on EVERY call!
// rust/core/src/graphql/duration.rs:169, 419
let chars: Vec<char> = value.chars().collect();
```

#### After
```rust
// 1. Drop UPPER() on ASCII LIKE patterns in filter.rs; format upper_col lazily only when needed.
// 2. Single-range seekable keyset predicate in order_by.rs:
sql: format!("({column} >= ? AND ({column} > ? OR {id_column} > ?))"),
// 3. Schema depth cap + bounded 128-entry parsed-AST cache extension in schema.rs:
Schema::build(Query::default(), Mutation::default(), Subscription::default())
    .limit_depth(20)
    .extension(ParsedQueryCache::new(128))
// 4. Zero-alloc &'static slice guard in require_permissions.rs:
#[derive(Clone, Copy, Debug)]
pub struct RequirePermissions { pub permission: &'static [UserPermission] }
// 5. Pure ASCII &[u8] slicing in graphql/duration.rs + std::fmt::Write into String::with_capacity(24).
```

#### Benchmark & Verification Harness
Verify `EXPLAIN QUERY PLAN` for cursor-paginated `chapters(after: ..., first: 50)` uses a single `SEARCH` range seek, verify `limit_depth(20)` passes all 554 replay cases + introspection, and benchmark `Duration::parse` (0 allocs).

---

### #24. `config/` $O(K^2 L)$ Full-Document Re-Parse Upgrade Loop, `LazyLock` `REFERENCE` HOCON Cache & Borrowing `editor.rs` Scanner
- **Category:** Algorithm / Startup / Memory | **Impact:** Medium–High | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #9`
- **Locations:**
  - `rust/core/src/config/upgrade.rs:83-126`
  - `rust/core/src/config/mod.rs:117-127, 163-168, 209-215`
  - `rust/core/src/config/editor.rs:1-83, 172-209`, `rust/core/src/config/render.rs:48-106`

#### Deep Diagnosis
1. **$O(K^2 \cdot L)$ config upgrade (`upgrade.rs:104-124`):** Loops over all $K \approx 65$ `server.*` keys calling `set_server_value(&doc, key, &rendered)` on each one — re-scanning the entire ~12 KB file and cloning `doc` 65 times (**~4,225 field parses + ~800 KB copied text**) instead of 1 single-pass scan & output build! Plus `ref_keys.contains(p)` (`upgrade.rs:99`) is an $O(K^2)$ `Vec` linear scan.
2. **2× disk read + 2× `hocon::parse(REFERENCE)` + 2× `hocon::parse(user_text)` on every boot (`config/mod.rs:117-127, 163-168`):** `REFERENCE` is a compile-time `const &str`, yet is re-parsed on every `upgrade()`, `merged()`, `file_values()`, and `reset()`. And `open()` re-reads `server.conf` even when `upgrade()` returns `None`!
3. **Unnecessary per-key/per-scalar allocations in `editor.rs` & `render.rs`:** `Scanner::key()` allocates `String::from_utf8_lossy(...).into_owned()` for every unquoted key instead of borrowing `Cow<'a, str>`; `render.rs::write()` allocates temporary `String`s for every number/quoted string instead of writing directly into `out: &mut String`.

#### Before
```rust
// rust/core/src/config/upgrade.rs:104-112
let mut doc = REFERENCE.to_owned();
for (path, value) in entries.iter().filter(|(p, _)| p.first().is_some_and(|f| f == "server")) {
    if path.len() == 2 && has(&reference, path) {
        doc = set(doc, &path[1], &to_json(value)); // re-parses & clones ENTIRE 12 KB doc x 65!
    }
}
// rust/core/src/config/mod.rs:163-168
let text = fs::read_to_string(&file)?;
if let Some(next) = upgrade::upgrade(&text)? { fs::write(&file, next)?; }
let text = fs::read_to_string(&file)?; // redundant 2nd disk read!
let values = Mutex::new(server_values(&merged(&text)?)); // re-parses REFERENCE + user_text!
```

#### After
```rust
// 1. Cache static REFERENCE parse once with LazyLock in config/mod.rs:
static PARSED_REFERENCE: LazyLock<Result<hocon::Config, String>> =
    LazyLock::new(|| hocon::parse(REFERENCE).map_err(|e| e.to_string()));
// In ServerConfig::open: reuse `next` when upgrade returns Some(next), else reuse `text` (1 disk read!).

// 2. Single-pass batch editor `set_server_values(text: &str, updates: &HashMap<&str, String>)` in editor.rs
//    (O(L + K): 1 scan with Cow<'a, str> keys, 1 String::with_capacity(text.len() + 256) allocation!):
pub fn set_server_values(text: &str, updates: &HashMap<&str, String>) -> Option<String> {
    let fields = fields(text)?;
    if fields.iter().any(|f| f.path.len() == 1 && f.path[0] == "server") { return None; }
    let mut out = String::with_capacity(text.len() + 256);
    let mut cursor = 0;
    for f in &fields {
        if f.path.len() == 2 && f.path[0] == "server"
            && let Some(rendered) = updates.get(f.path[1].as_ref())
        {
            out.push_str(&text[cursor..f.value_start]);
            push_indented(&mut out, rendered, line_indent(text, f.start));
            cursor = f.value_end;
        }
    }
    out.push_str(&text[cursor..]);
    Some(out)
}
```

#### Benchmark & Verification Harness
Verify byte-for-byte parity with the 2 JVM config fixtures via `cargo test --manifest-path rust/core/Cargo.toml config`, and time 1,000 `upgrade()` calls (expected: >20× faster).

---

### #25. KOReader 8-Query `sync_settings` → 1 Query, Stack `[u8; 1024]` `hash_reader` + `spawn_blocking`, & Direct Numeric Casts
- **Category:** Database / Concurrency / Memory | **Impact:** Medium–High | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #3, #17, #22`
- **Locations:**
  - `rust/core/src/koreader/store.rs:86-150, 268-270`
  - `rust/core/src/koreader/service.rs:207-232, 325`
  - `rust/core/src/koreader/hash.rs:17-41, 114-170`, `rust/core/src/koreader/models.rs:11-38, 156-179`

#### Deep Diagnosis
1. **8 sequential `usersettings` queries per KOReader sync (`service.rs:207-221`):** `credentials` (3 `SELECT`s) + `stored_or_generated_device_id` (1 `SELECT`) + `user_settings` (4 `SELECT`s) = **8 sequential SQLite queries** instead of **1 `IN (...)` query**! `set_credentials` (3 commits) and `clear_credentials` (4 commits) likewise run individual autocommitted statements.
2. **12–36 heap `Vec::new()` allocs per `hash_reader` + blocking `hash_file` on Tokio thread (`hash.rs:31-38`, `service.rs:325`):** `hash_reader` seeks properly (12 × 1 KB chunks), *but* allocates a fresh `Vec::new()` on every chunk instead of reusing a stack `[u8; 1024]`, and `service.rs:325` executes file I/O directly on Tokio workers!
3. **Heap-string numeric casts (`models.rs:156`, `store.rs:268`, `hash.rs:169`):** `value.to_string().parse::<f32>()` / `value.trunc().to_string().parse::<i32>()` allocate heap `String`s just to avoid `as` casts! Plus `ChecksumMethod::parse` / `ConflictStrategy::parse` allocate `.to_uppercase()` instead of `eq_ignore_ascii_case`.

#### Before
```rust
// rust/core/src/koreader/hash.rs:31-38, 169
let mut buffer = Vec::new();
if (&mut *input).take(1024).read_to_end(&mut buffer).is_err() { return None; } // 12 Vec allocs/file!
...
// rust/core/src/koreader/models.rs:156-158 & store.rs:268-270
pub fn int_to_f32(value: i32) -> f32 { value.to_string().parse().unwrap_or_default() }
fn narrow_f32(value: f64) -> f32 { value.to_string().parse().unwrap_or_default() }
```

#### After
```rust
// 1. Single `SELECT key, value FROM usersettings WHERE user_id = ?1 AND key IN (...)` in koreader/store.rs (8 -> 1 query!).
// 2. Stack [u8; 1024] buffer in koreader/hash.rs::hash_reader + spawn_blocking in service.rs:325:
let mut buf = [0u8; 1024];
// loop reading up to 1024 bytes into `&mut buf[..]` -> 0 heap allocations!
// 3. Direct 1-instruction casts (0 allocations):
#[expect(clippy::cast_precision_loss)] pub const fn int_to_f32(value: i32) -> f32 { value as f32 }
#[expect(clippy::cast_possible_truncation)] const fn narrow_f32(value: f64) -> f32 { value as f32 }
```

#### Benchmark & Verification Harness
Run `cargo test --manifest-path rust/core/Cargo.toml koreader` and verify 8 → 1 DB query per `sync_settings` call.

---

### #26. DB Planner Stats (`ANALYZE`), WAL Lifecycle (`wal_autocheckpoint`/`TRUNCATE`), 8 KB Fresh `page_size`, & `INFLIGHT` Uncontended Clone Skip
- **Category:** Database / Memory / I/O | **Impact:** Medium–High | **Effort:** Low | **Status:** Drop-in | **Deepens:** `OPTIMIZATIONS.md #6, #11`
- **Locations:**
  - `rust/core/src/db/mod.rs:11-25`, `rust/app/src/main.rs` (graceful shutdown), `rust/core/src/backup/import.rs`
  - `rust/core/src/pages/cache.rs:135-182`, `rust/core/src/local/cover.rs:47-58`

#### Deep Diagnosis
1. **Zero `ANALYZE`, `wal_autocheckpoint`, `wal_checkpoint(TRUNCATE)`, or `page_size` tuning (`db/mod.rs`):** After a 50k-chapter restore or library update, `<db>-wal` stays multi-MB across restarts (degrading WAL-index lookups and boot recovery); without `ANALYZE`, the query planner lacks cardinality stats for skewed columns (`is_downloaded = 1` vs `read = 1`); fresh DBs use 4 KB pages causing overflow-page chaining on `manga.description` blobs.
2. **Unconditional multi-MB `Vec<u8>` clone on every uncontended image cache miss (`pages/cache.rs:159-161, 179-181`):** `claim_inflight` holds 1 `watch::Receiver` in `INFLIGHT`. When no other request is waiting (99%+ of fetches, `tx.receiver_count() == 1`), line 180 still runs `Arc::new(result.clone())` — deep-copying a 2–8 MB manga page right before `guard` drops and frees the `Arc`! Also, when a leader cancels with 2+ waiters, line 142 errors out the 2nd waiter instead of retrying.
3. **Redundant `File::create` before `create_dir_all` + `fs::write` in `local/cover.rs:51-57`.**

#### Before
```rust
// rust/core/src/pages/cache.rs:179-182
if let Some(tx) = guard.tx.take() {
    let _ = tx.send(InflightOutcome::Ready(Arc::new(result.clone()))); // clones 5 MB even with 0 waiters!
}
Ok(result)
```

#### After
```rust
// 1. In pages/cache.rs:179 — skip multi-MB clone when only the map entry receiver exists:
if let Some(tx) = guard.tx.take() && tx.receiver_count() > 1 {
    let _ = tx.send(InflightOutcome::Ready(Arc::new(result.clone())));
}
// 2. In db/mod.rs:
//    - On fresh DB (version == 0, before SCHEMA): `PRAGMA page_size = 8192;`
//    - On open: `PRAGMA wal_autocheckpoint = 1000;`
//    - After bulk backup restore / H2 migrate & on graceful shutdown in app/src/main.rs:
//      `ANALYZE;` (verify support on turso 0.9.0-pre.8) + `PRAGMA wal_checkpoint(TRUNCATE);`
// 3. In local/cover.rs: remove `File::create(&path)?` and run `create_dir_all(parent)` before `fs::write`.
```

#### Benchmark & Verification Harness
Verify `PRAGMA wal_checkpoint(TRUNCATE)` shrinks `<db>-wal` to 0 bytes after a 50k-chapter restore; verify `pages/cache.rs` performs 0 extra `Vec<u8>` clones on uncontended fetches.

---

## Tier 4 — ADR-Gated Deeper Architectural Shifts (`[ADR required]`, Items #27–#28)

### #27. `[ADR required]` Box `memo: Option<Box<Map>>` (72–80 B → 8 B) & `Option<Box<ChapterSummary>>` (224 B → 8 B) + `CompactString`/`Arc<str>` Across Public Domain Structs
- **Category:** Memory Layout / Heap-Per-Field | **Impact:** Critical | **Effort:** Medium | **Status:** `[ADR required]` (public field type changes on `Chapter`, `MangaData`, `Manga`, `SManga`, `SChapter`) | **Deepens:** `OPTIMIZATIONS.md #25`
- **Locations:**
  - `rust/core/src/chapter/model.rs:17-38` (`Chapter`: **240 B → 152 B, −37%**)
  - `rust/core/src/manga/model.rs:16-61, 84-136` (`MangaData`: **616 B → 288 B, −53%**, `MangaRow`)
  - `rust/core/src/library/model.rs:116-138` (`Manga`: **368 B → 208 B, −43%**)
  - `rust/source-api/src/types.rs:21-34, 59-66` (`SManga`: **232 B → 168 B**, `SChapter`: **144 B → 80 B**)

#### Deep Diagnosis & Byte-Size Math (5,000 Manga / 50,000 Chapters)
- `serde_json::Map` (72 B with `preserve_order`, 24 B without) and `serde_json::Value` (80 B / 32 B) are stored **inline unboxed** on every single `Chapter`, `MangaData`, `Manga`, `SManga`, and `SChapter`, even though `memo` is `"{}"` 99.9% of the time!
- `MangaData` (`manga/model.rs:58`) embeds `last_chapter_read: Option<ChapterSummary>` (**224 B unboxed!**), which is `None` in `into_manga_data:132` for every source browse and list response!
- `MangaData` and `Manga` store `source_id: String` (allocating `i64.to_string()` per manga) and `thumbnail_url: String` (allocating `"/api/v1/manga/{id}/thumbnail"` per manga); `MangaRow` stores `update_strategy: String` (`"ALWAYS_UPDATE"`) only to parse it into a 1-byte enum!
- **Combined 5,000-manga / 50,000-chapter savings:**
  - `Chapter` (50k): **−4.4 MB inline** and **200k → 65k heap allocations (−67%)** (via `Option<Box<Map>>`, `Box<str>`, interned `Option<Arc<str>>` scanlator, `CompactString` name).
  - `MangaData` (5k): **−1.64 MB inline** and **−10,000 heap allocations**.
  - `Manga` (5k in `UpdaterState`): **−800 KB inline** and **70k → 20k heap allocations (−71%)**.
  - `SChapter` (50k during update/sync): **−3.2 MB inline**.

#### Before
```rust
// rust/core/src/manga/model.rs:37-61 — sizeof::<MangaData>() == 616 B!
pub struct MangaData {
    pub source_id: String,                        // 24 B + heap alloc for i64
    pub thumbnail_url: String,                    // 24 B + heap alloc for "/api/v1/manga/{id}/thumbnail"
    pub last_chapter_read: Option<ChapterSummary>,// 224 B UNBOXED!
    pub memo: JsonValue,                          // 80 B UNBOXED!
    // ...
}
// rust/core/src/chapter/model.rs:17-38 — sizeof::<Chapter>() == 240 B!
pub struct Chapter {
    #[serde(skip)]
    pub memo: Map<String, JsonValue>,             // 72 B UNBOXED!
    // ...
}
```

#### After
```rust
// ADR-gated public struct layout with zero JSON wire change (via serde serialize_with / custom impl):
pub struct Chapter {
    pub id: i32,
    pub url: Box<str>,
    pub name: CompactString,
    pub scanlator: Option<Arc<str>>,
    pub real_url: Option<Box<str>>,
    #[serde(skip)]
    pub memo: Option<Box<Map<String, JsonValue>>>, // 8 B (None == "{}")
    // ... scalars ...
}
pub struct MangaData {
    #[serde(serialize_with = "serialize_i64_as_string")]
    pub source_id: i64,
    pub last_chapter_read: Option<Box<ChapterSummary>>, // 8 B!
    pub memo: Option<Box<Map<String, JsonValue>>>,      // 8 B!
    // ...
}
```

#### Benchmark & Verification Harness
Add `const` `size_of` assertions (`Chapter <= 160`, `MangaData <= 304`, `Manga <= 224`, `SChapter <= 88`) and run full REST/GraphQL/backup/replay suites to confirm identical JSON serialization.

---

### #28. `[ADR required]` Move SyncYomi Versioning Into Rust Write Paths (Drop `AFTER UPDATE` Triggers) & Evaluate App-Level Global Allocator
- **Category:** Database / Allocator | **Impact:** High | **Effort:** Medium | **Status:** `[ADR required]` | **Deepens:** `OPTIMIZATIONS.md #1`
- **Locations:**
  - `rust/core/src/db/schema.sql:295-326` (`update_manga_user`, `update_chapter_user`, `update_category_version`)
  - `rust/app/Cargo.toml` + `rust/app/src/main.rs` (app-binary-only global allocator — keeping `turso` `default-features = false`!)

#### Deep Diagnosis
1. **Eliminating the remaining 2× write amplification on every active reading write (`rust/research/turso.md:97-98` explicitly anticipated this!):** Even after Tier 1 `#1` eliminates double-cascades and backup-restore triggers, every single page turn (`update_chapter_progress`), mark-read (`updateChapters`), and bookmark still executes **2 full row writes** because `update_chapter_user` is an `AFTER UPDATE` trigger! Computing `version = version + 1, last_modified_at = unixepoch()` directly inside the `UPDATE chapteruser SET ...` SQL statement (when `!is_syncing`) drops writes from **2× → 1×** on every single user interaction (and lets you skip versioning entirely when SyncYomi is disabled if desired).
2. **App-level global allocator (`mimalloc` / `tikv-jemallocator`) in `suwayomi-server` binary ONLY:** `AGENTS.md` forbids enabling `turso`'s `mimalloc` feature because a library crate must never hijack `#[global_allocator]` (and breaks library tests/consumers). Evaluating an opt-in allocator *solely* in the leaf binary `rust/app/src/main.rs` (benchmarked on Windows MSVC & Linux musl/glibc under concurrent 5k-manga GraphQL + thumbnail + backup traffic) often cuts multi-threaded allocation latency by 15–30% and reduces RSS fragmentation after large backup/resize bursts — **only** if benchmarks prove a net win over the OS allocator and CI stays clean across all 6 ADR-007 targets.

#### Before
```sql
-- Every page turn runs 2 UPDATEs on chapteruser:
-- 1) Rust: UPDATE chapteruser SET last_page_read = ? WHERE chapter = ? AND user_id = ?
-- 2) Trigger: UPDATE chapteruser SET version = NEW.version + 1, last_modified_at = unixepoch() WHERE id = NEW.id
```

#### After
```sql
-- Single 1x write directly in Rust (after ADR drops update_chapter_user trigger):
UPDATE chapteruser
SET last_page_read = ?1,
    version = CASE WHEN last_page_read IS NOT ?1 THEN version + 1 ELSE version END,
    last_modified_at = CASE WHEN last_page_read IS NOT ?1 THEN unixepoch() ELSE last_modified_at END
WHERE chapter = ?2 AND user_id = ?3;
```

#### Benchmark & Verification Harness
Benchmark 10,000 sequential `update_chapter_progress` writes (expected: ~1.6–2× faster, 50% smaller WAL) and run a 60 s mixed-workload RSS soak test comparing system allocator vs `mimalloc`/`jemalloc` on `suwayomi-server` against a scratch `rootDir`.

---

## Unified Deep-Pass Verification & Regression Harness

> [!CAUTION]
> **Standing Safety Rule (`rust/AGENTS.md`):** NEVER run `suwayomi-server` or any benchmark against `%LOCALAPPDATA%\Tachidesk`. Always pass `-Dsuwayomi.tachidesk.config.server.rootDir=<scratch>` or run via `cmd /c record-server-rust.cmd`.

### 1. Compile-Time Memory Layout Regression Guard (`rust/core/src/layout_tests.rs`)
Add a `#[cfg(test)]` module that fails compilation immediately if a future PR accidentally unboxes a large struct into a hot enum or inflates an `Error` type:
```rust
#[cfg(all(test, target_pointer_width = "64"))]
mod layout_guards {
    use std::mem::size_of;
    #[test]
    fn hot_type_sizes_stay_bounded() {
        assert!(size_of::<crate::graphql::node_list::Node>() <= 72);
        assert!(size_of::<crate::backup::Backup>() <= 128);
        assert!(size_of::<crate::backup::BackupChapter>() <= 176);
        assert!(size_of::<crate::graphql::errors::Error>() <= 16);
        assert!(size_of::<crate::graphql::types::MangaType>() <= 192);
        assert!(size_of::<crate::graphql::types::ChapterType>() <= 128);
        assert!(size_of::<crate::graphql::types::ExtensionType>() <= 176);
    }
}
```

### 2. Automated Soak & Bounds Verification Checklist
1. **Offline Boot Gate (#3):** Start `suwayomi-server` with a scratch `rootDir` (containing pre-extracted `webUI/`) and unreachable outbound network → assert `/api/v1/about` returns `200 OK` in **< 500 ms** (previously 24–36 s!).
2. **Thumbnail Stampede Gate (#4):** Fire 60 concurrent cold cover requests (3000×4000 JPEGs) → assert peak RSS **< 300 MB**, 0 HTTP 200 empty bodies, and 0 corrupt JPEGs; call `clear_thumbnail` and assert 0 files remain in `resized/`.
3. **WS & OOM Gate (#6, #10):** POST a 32 MB JSON body to `/api/graphql` (assert `413`), open a `graphql-transport-ws` socket and execute 100 sequential queries reusing ID `"1"` (assert 0 `4409` errors and `operations.is_empty()`), and verify a stalled receiver disconnects within 30 s.
4. **SQL Plan & Trigger Gate (#1, #2, #8, #15, #16):** Assert `EXPLAIN QUERY PLAN` shows **zero `USE TEMP B-TREE`** on `LatestReadChapterForMangaDataLoader` / `HighestNumberedChapterForMangaDataLoader` and **`COVERING INDEX`** on `MangaCountForCategoryDataLoader` / `CategoryCountForMangaDataLoader`.
5. **Mandatory Commit Gates (`rust/AGENTS.md`):**
```powershell
cargo fmt --all -- --check --manifest-path rust/core/Cargo.toml
cargo clippy --manifest-path rust/core/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path rust/core/Cargo.toml
cargo build --release --manifest-path rust/app/Cargo.toml
# Git Bash: MSYS_NO_PATHCONV=1 rust-anything app replay . --build "cmd /c record-server-rust.cmd"
```
