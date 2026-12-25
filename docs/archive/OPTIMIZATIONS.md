# Suwayomi-Server Rust Port — Exhaustive Pareto Optimization Guide

> **Scope:** `rust/core` (`suwayomi-core`, 294 prod files / ~71.8k LOC), `rust/app` (`suwayomi-server`), `rust/source-api` (`suwayomi-source-api`), and Cargo build/workspace configuration.  
> **Optimization Lens:** Full spectrum (runtime latency/throughput, RAM/allocations, database/SQL, async I/O & concurrency, WASM runtime, compile time/binary size, and structural Kotlin-to-Rust architecture), **Pareto-weighted for a large self-hosted library (500–5,000+ manga, 50,000+ chapters, active reading, downloads, library updates, and backups)**.  
> **Hard Constraints (`rust/AGENTS.md`, `rust/research/turso.md`):**
> - Zero `unsafe` (`unsafe_code = "forbid"` in all crates)
> - Zero production `.unwrap()` / `.expect()` / `panic!()`
> - `turso = { version = "=0.9.0-pre.8", default-features = false }` (never enable `mimalloc` or `tls-aws-lc`; pure-Rust `simd` is safe to evaluate)
> - `reqwest = "0.12"` (stay on 0.12 native TLS)
> - 554/554 `app replay` parity (anything touching WIT, public API types, or contract behavior is tagged **`[ADR required]`**)
> - **Never run against `%LOCALAPPDATA%\Tachidesk`**: every benchmark/server run MUST pass `-Dsuwayomi.tachidesk.config.server.rootDir=<scratch>` or use `cmd /c record-server-rust.cmd`.

---

## Executive Summary: Pareto 80/20 Impact Matrix

| Rank | Tier | Optimization | Category | Impact | Effort | Key Gain (5k Manga / 50k Chapters) | Status |
|---:|---|---|---|---|---|---|---|
| **1** | **T1** | Missing Secondary Indexes + Drop Redundant Indexes + Sargable `COALESCE` Lowering | DB | Critical | Low–Med | Eliminates full-table scans on `manga`, `mangauser`, `chapteruser`, `categorymanga`, `trackrecord` (10–100× query speedup) | Drop-in |
| **2** | **T1** | Backup Restore & Export Overhaul (Single Tx + Preload Map + Multi-Row Batch + Bulk Export) | DB / I/O | Critical | Med | Cuts real `.tachibk` restore from ~6 s → <500 ms (1,000+ commits → 1); cuts export from 54,000+ queries → 6 | Drop-in |
| **3** | **T1** | Offload Blocking CPU/FS/JIT/Crypto Off Tokio Workers (`wasm.rs`, `bcrypt`, `pages`, `download`, `backup`, `webui`) | Concurrency | Critical | Low–Med | Eliminates 100 ms–2 s Tokio executor stalls (Cranelift JIT, bcrypt cost-12, ZIP/FS/gzip) | Drop-in |
| **4** | **T1** | Release Build Profile (`[profile.release]`), Unified Cargo Workspace & `wasmtime` Feature Trim | Build / Runtime | High | Trivial–Low | +10–20% runtime speed, −30–50% binary size, −50% clean build time/disk, drops ~20 crates + C `zstd-sys` | Drop-in |
| **5** | **T1** | Library Updater: Stop 10k Clones/sec Under Mutex, Cut ~25k Redundant SQL Queries & O(N²) Scans | Concurrency / DB / Mem | Critical | Low–Med | Eliminates ~10k–13k `Manga` deep clones/sec (0 subscribers) and ~25k SQL queries per 5k-manga update | Drop-in |
| **6** | **T1** | Reading & Thumbnail Hot Path: Single-Open Cached CBZ, Eliminate Quadruple Dir-Scan & Write-Then-Read | I/O / Memory | High | Low–Med | 2–4× faster cover grid & CBZ page reads; eliminates double ZIP central-dir parse & duplicate multi-MB disk reads | Drop-in |
| **7** | **T1** | Chapter Downloader: `Stored` CBZ, Eliminate Double Page Write, Batched Queue SQL & Bounded Parallel Pages | CPU / I/O / DB | High | Med | 3–10× faster chapter downloads; cuts 1,000-chapter enqueue from 4,000+ autocommitted queries → ~10 | Drop-in |
| **8** | **T1** | GraphQL Hot Path: Skip 4-Query Pagination, Direct JSON (No `Value` DOM), Reuse DB Connection Across Loaders | DB / Memory / CPU | High | Med | Cuts GraphQL queries/request by 3–10×; halves JSON latency & peak RAM on 5–15 MB library payloads | Drop-in |
| **9** | **T1** | Per-Request HTTP Hot Path: Lock-Free `ServerConfig` & `SessionStore`, Zero-Clone Middleware, `Copy` `UserType` + JWT Cache | Concurrency / HTTP | High | Low–Med | Eliminates per-request `HeaderMap` clone, global `Mutex` contention, O(S) session sweep & per-request DB auth hit | Drop-in |
| **10** | **T1** | Kotlin `util/` Hot Algorithms: Zero-Alloc Natural Sort (`lang.rs`) & Low-Alloc `ChapterRecognition` (`chapter.rs`) | Algorithm / Mem | High | Low | 10–30× faster natural sort (0 `Vec<u16>` allocs); 5–10× faster chapter parsing across 50k chapters | Drop-in |
| **11** | **T2** | Turso Connection Pool, Tuning PRAGMAs (`busy_timeout`, `synchronous`, `cache_size`), Prepared Stmt Cache & `simd` Feature | DB | High | Med | Prevents `SQLITE_BUSY` under concurrent writers; cuts SQL re-parse cost across 52 `db::connect` sites | Drop-in |
| **12** | **T2** | `LocalSource`: Fix O(M²) Directory Walks, `stat()` Inside Sort Comparator & Double Archive Opens | Algorithm / I/O | High | Low–Med | Cuts 5k-manga local browse from 75M syscalls → ~5k; eliminates O(N log N) `stat()` calls | Drop-in |
| **13** | **T2** | `WasmHost`: Safe On-Disk Cache, Shared Host Across Installs, Parallel Engine Compile, Pooling & Epoch Limits | WASM / Startup | High | Med | 5–20× faster warm startup; 4–8× faster cold startup; stops `Engine`/`Client` leaks on install | Drop-in |
| **14** | **T2** | `HostHttp`: Guard Empty UA Map, Zero-Copy `Vec::from(Bytes)`, Request Timeouts & `DashMap` | HTTP / Memory | High | Low | Eliminates multi-MB memcpy per page fetch, per-request URL parse + `RwLock`, and hung-connection permit leaks | Drop-in |
| **15** | **T2** | SQL Anti-Patterns: `category_manga` Triple Scan, `get_recent_chapters` Full-Table Load, `IN (SELECT)` → `EXISTS` | DB / Memory | High | Low | 100–2,500× less RAM on recent chapters; 3× fewer chapter joins on library categories | Drop-in |
| **16** | **T2** | Batch Autocommitted Write Loops (`updateChapters`, `updateMangas`, `track_ops`, `user_settings`, `chapter/ops`) | DB | High | Low–Med | Turns 500-chapter mark-read from 500 fsyncs → 1 transaction; single-SQL bulk clamps/deletes | Drop-in |
| **17** | **T2** | Eliminate Remaining N+1 Queries (Settings 31→1, Source Browse, OPDS Chapters, Zero-DB Track `display_score`) | DB | High | Low–Med | Cuts `settings` query from 31→1 SQL; eliminates DB round-trips for tracker `display_score` | Drop-in |
| **18** | **T2** | `chapter::ops` O(N²) Diff/Update & Skip Unchanged Chapter `UPDATE`s + `category_manga` HashSet | Algorithm / DB | High | Low | Cuts 1k-chapter sync from 2M scans + 1k `UPDATE`s → 1k lookups + only changed rows | Drop-in |
| **19** | **T2** | Zero-Copy Archive Size Math (Folder CBZ) & Cached ETag Thumbnail 304 Fast Path | I/O / Memory | High | Low | Stops OPDS from zipping GBs in RAM just to read `len()`; stops thumbnail 304s from hashing full images | Drop-in |
| **20** | **T2** | OPDS Streaming XML Writer (No Cloned DOM) & Pre-Flattened Zero-Alloc i18n Bundles | Memory / CPU | Med–High | Low–Med | Eliminates tens of thousands of XML DOM/indent/i18n allocations per OPDS feed | Drop-in |
| **21** | **T2** | WebUI Single-Extract Staging + Streaming MD5 + Direct Serve & `unmatched.rs` Single `metadata` | I/O / Concurrency | Med–High | Low–Med | Halves WebUI install I/O (extract once instead of 2× + copy); halves static asset `stat()` syscalls | Drop-in |
| **22** | **T2** | Extension Store Single-Pass JSON + Skip Unchanged Upserts, Guest Direct JSON, MAL/KOReader Parallel HTTP, SyncYomi/H2Migrate Fixes | HTTP / DB / Mem | Med–High | Low–Med | 3–5× faster MAL/KOReader batch; eliminates double JSON DOM on stores & WASM guest; speeds H2 migration | Drop-in |
| **23** | **T3** | Split Monolithic `suwayomi-core` (98k LOC) Into Workspace Crates (`graphql`, `track`, `opds`, `source-host`) | Build / DX | High (DX) | Med | 3–5× faster incremental rebuilds; isolates `async-graphql` & `wasmtime` proc-macros | Drop-in |
| **24** | **T3** | Replace Closed `Arc<dyn>` + `#[async_trait]` Hierarchies (`Tracker`, `Source`, 1-Impl Interfaces) With Enums/Concrete Types | Structural / Mem | Med | Med | Eliminates 28 `#[async_trait]` `Box<Future>` allocs/call, vtables & duplicate `Vec`s | Drop-in |
| **25** | **T3** | Dependency Cleanup: Drop `quick-xml-037`, Remove Global `serde_json` `preserve_order`, Drop `compression-zstd` | Build / Mem | Med | Low | Removes duplicate `quick-xml`, global `IndexMap` JSON tax, and C `zstd-sys` compile step | Drop-in |
| **26** | **T3** | Lazy GraphQL `DataLoader`s (43 → On-Demand), `FxHashMap` + `with_capacity`, & Move-by-Value Conversions | Memory / CPU | Med | Low–Med | Simple GraphQL queries allocate 0 loaders instead of 43; eliminates hundreds of avoidable clones | Drop-in |
| **27** | **T3** | Fix `CHAPTER_MUTEXES` Memory Leak, `SqlFragment` O(K²) Concat, `shared_prefs.rs` Write Batching & `HostClient` Lock-Free Path | Memory / Concurrency | Med | Low | Fixes unbounded per-chapter mutex leak; eliminates 3× disk writes per tracker credential save | Drop-in |
| **28** | **T3** | `track/html.rs` Zero-Alloc Entity/Raw-Text Scanner, Typed Tracker JSON & `storage/markup.rs` O(1) Text / Short-Circuit `find_first` | Memory / Algorithm | Low–Med | Low–Med | Eliminates full-document lowercase clone on `<script>`, O(D×T) EPUB text amplification | Drop-in |
| **29** | **T3** | Consolidate 3,035-Line `settings_types.rs` Boilerplate & Reduce 267 `#[graphql(owned)]` Clones | Structural / Build | Low–Med | Med | Cuts largest proc-macro file in repo; reduces per-field GraphQL cloning | Drop-in |
| **30** | **T4** | Typed WIT Records Replacing JSON String RPC in `source-api/wit/extension.wit` | WASM | High | High | Eliminates 2× JSON ser/de across WIT boundary for 50k+ chapters & pages | **`[ADR required]`** |
| **31** | **T4** | Zero-Copy `bytes::Bytes` & Streaming `Body::from_stream` Across `pages/`, `rest/`, `download/`, `Source` | Memory / I/O | High | High | Cuts peak RAM during concurrent CBZ/backup/page serving from hundreds of MB → constant ~64 KB/stream | **`[ADR required]`** |
| **32** | **T4** | `UpdateJob` `Arc<Manga>` Public Field + Turso MVCC (`BEGIN CONCURRENT`) Evaluation | Concurrency / DB | Med–High | Med–High | Zero-clone update event pipeline; concurrent DB writers once Turso MVCC stabilizes | **`[ADR required]`** |

```mermaid
xychart-beta
    title "Pareto Cumulative Impact by Optimization Tier (Large Library Workload)"
    x-axis ["Tier 1 (#1-10)", "Tier 2 (#11-22)", "Tier 3 (#23-29)", "Tier 4 ADR (#30-32)"]
    y-axis "Cumulative % of Total Gain" 0 --> 100
    bar [68, 22, 5, 5]
    line [68, 90, 95, 100]
```

---

## Tier 1 — The Vital Few (Top ~20% of Work → ~80% of Real-World Gains)

### #1. Missing Secondary Indexes, Redundant Index Cleanup, & Sargable `COALESCE` Lowering
- **Category:** Database / Query Planner | **Impact:** Critical | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/db/schema.sql:96-128, 155-156, 212-214, 249-252`
  - `rust/core/src/db/mod.rs:10-25`
  - `rust/core/src/graphql/api_manga/manga_query.rs:168-177, 363-372`
  - `rust/core/src/graphql/api_manga/chapter_query.rs:178-201, 290-309, 325-329`

#### Kotlin/Java Carryover Diagnosis
1. **Zero secondary indexes on `manga`:** `schema.sql:96-114` faithfully mirrors the H2 schema where `manga` has no index on `(source, url)` or `(source)`. Every source browse (`WHERE m.source = ? AND m.url = ?`), backup restore lookup, and `MangaForSourceDataLoader` full-scans `manga` (10k+ rows once you've browsed sources).
2. **Missing user-leading composite indexes:** `mangauser` only has `UNIQUE(manga, user_id)` — filtering `WHERE user_id = ? AND in_library = 1` cannot index-seek by user. `categorymanga` lacks `(user_id, manga)`. `trackrecord` lacks `(user_id, sync_id)`. `chapter` lacks `(manga, chapter_number DESC, source_order DESC)` and partial `(koreader_hash)`. `page` only has `UNIQUE("index", chapter)` and `(chapter)`, forcing a sort on `WHERE chapter = ? ORDER BY "index"`.
3. **Write-amplifying redundant indexes:** `idx_chapter_manga (manga)` duplicates the leftmost prefix of `chapter_manga_source_order (manga, source_order)`; `idx_category_id_user_id (id, user_id)` and `idx_trackrecord_id_user_id (id, user_id)` lead with the `INTEGER PRIMARY KEY`.
4. **Non-sargable `COALESCE(col, 0)` predicates:** GraphQL's Kotlin Exposed port wraps every `LEFT JOIN` column (`mangauser.in_library`, `chapteruser.read`, `chapteruser.is_downloaded`, `chapteruser.bookmark`, `chapteruser.last_read_at`) in `COALESCE(..., 0)`. Even where composite indexes ALREADY exist (`chapteruser_user_read_chapter`, `chapteruser_user_last_read_at_chapter`, `chapteruser_user_downloaded_chapter`), SQLite/Turso **cannot use an index on an expression** and cannot promote `LEFT JOIN` to `INNER JOIN`, turning every WebUI library/updates/downloads query into a 50k-row scan.

#### Before
```sql
-- rust/core/src/db/schema.sql:155-156, 214, 251 (redundant indexes; zero indexes on manga)
CREATE INDEX idx_chapter_manga ON chapter (manga);
CREATE INDEX chapter_manga_source_order ON chapter (manga, source_order);
CREATE INDEX idx_category_id_user_id ON category (id, user_id);
CREATE INDEX idx_trackrecord_id_user_id ON trackrecord (id, user_id);
```
```rust
// rust/core/src/graphql/api_manga/manga_query.rs:168-172
push_eq_bool(
    &mut frags,
    "COALESCE(mangauser.in_library, 0)",
    self.in_library,
);
// rust/core/src/graphql/api_manga/chapter_query.rs:290-296
if let Some(f) = &self.is_read
    && let Some(frag) = boolean_filter_to_sql("COALESCE(chapteruser.read, 0)", f)
{
    frags.push(frag);
}
```

#### After
```sql
-- Append to schema.sql (and apply idempotently in db::open when user_version < 2):
CREATE INDEX IF NOT EXISTS idx_manga_source_url ON manga (source, url);
CREATE INDEX IF NOT EXISTS idx_mangauser_user_in_library ON mangauser (user_id, in_library, manga);
CREATE INDEX IF NOT EXISTS idx_mangauser_user_in_library_at ON mangauser (user_id, in_library, in_library_at DESC, manga);
CREATE INDEX IF NOT EXISTS idx_chapter_manga_number ON chapter (manga, chapter_number DESC, source_order DESC);
CREATE INDEX IF NOT EXISTS idx_page_chapter_index ON page (chapter, "index");
CREATE INDEX IF NOT EXISTS idx_categorymanga_user_manga ON categorymanga (user_id, manga);
CREATE INDEX IF NOT EXISTS idx_trackrecord_user_sync ON trackrecord (user_id, sync_id);
CREATE INDEX IF NOT EXISTS idx_chapter_koreader_hash ON chapter (koreader_hash) WHERE koreader_hash IS NOT NULL;

DROP INDEX IF EXISTS idx_chapter_manga;
DROP INDEX IF EXISTS idx_category_id_user_id;
DROP INDEX IF EXISTS idx_trackrecord_id_user_id;
```
```rust
// Sargable lowering helper in rust/core/src/graphql/filter.rs:
pub fn default_false_eq_sql(column: &str, value: bool) -> SqlFragment {
    if value {
        SqlFragment::new(format!("{column} = ?"), vec![Value::Integer(1)])
    } else {
        SqlFragment::new(
            format!("({column} = ? OR {column} IS NULL)"),
            vec![Value::Integer(0)],
        )
    }
}

pub fn default_zero_long_filter_to_sql(column: &str, filter: &LongFilterInput) -> Option<SqlFragment> {
    if filter.equal_to.is_none()
        && filter.not_equal_to.is_none()
        && filter.less_than.is_none()
        && filter.less_than_or_equal_to.is_none()
        && filter.in_list.is_none()
        && filter.not_in.is_none()
        && filter.is_null.is_none()
        && filter.distinct_from.is_none()
        && filter.not_distinct_from.is_none()
        && let Some(gt) = filter.greater_than
        && gt >= 0
    {
        return Some(SqlFragment::new(format!("{column} > ?"), vec![Value::Integer(gt)]));
    }
    long_filter_to_sql(&format!("COALESCE({column}, 0)"), filter)
}
```
When top-level `AND` conditions guarantee `mangauser.in_library = 1` (or `chapteruser.is_downloaded = 1` / `chapteruser.last_read_at > 0`), emit `INNER JOIN mangauser` / `INNER JOIN chapteruser` so SQLite/Turso drives the query directly from the index.

#### Benchmark & Verification Harness
```rust
// Verify index usage with EXPLAIN QUERY PLAN in rust/core/src/db/tests.rs:
#[tokio::test]
async fn query_plans_use_secondary_indexes() {
    let (_dir, db) = temp_db().await;
    let conn = db::connect(&db).await.expect("connect");
    let queries = [
        "EXPLAIN QUERY PLAN SELECT id FROM manga WHERE source = 1 AND url = '/a'",
        "EXPLAIN QUERY PLAN SELECT m.id FROM manga m INNER JOIN mangauser mu ON mu.manga = m.id AND mu.user_id = 1 WHERE mu.in_library = 1",
        "EXPLAIN QUERY PLAN SELECT c.id FROM chapter c INNER JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = 1 WHERE cu.last_read_at > 0",
    ];
    for sql in queries {
        let mut rows = conn.query(sql, ()).await.expect("plan");
        let mut plan = String::new();
        while let Some(row) = rows.next().await.expect("next") {
            let detail: String = row.get(3).unwrap_or_default();
            plan.push_str(&detail);
            plan.push('\n');
        }
        assert!(plan.contains("USING INDEX") || plan.contains("SEARCH"), "full scan for {sql}:\n{plan}");
    }
}
```
Run `cargo test --manifest-path rust/core/Cargo.toml` and `MSYS_NO_PATHCONV=1 rust-anything app replay . --build "cmd /c record-server-rust.cmd"`.

---

### #2. Backup Restore & Export Overhaul (Single Transaction + Preload HashMap + Multi-Row Batch + Bulk Export)
- **Category:** Database / I/O / Memory | **Impact:** Critical | **Effort:** Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/backup/handlers/manga.rs:187-192, 357-384, 429-459, 700-1022, 1120-1208`
  - `rust/core/src/backup/import.rs:106-110, 287-344`
  - `rust/core/src/backup/export.rs:34-35`
  - `rust/core/src/backup/mod.rs:139-163`
  - `rust/core/src/backup/handlers/source.rs:8-58`, `rust/core/src/backup/validator.rs:24-32`

#### Kotlin/Java Carryover Diagnosis
`rust/MAP.md` records that restoring a real `.tachibk` in release mode takes **~6 seconds**. Profiling the code reveals **five compounding Kotlin-port bottlenecks**:
1. **1,000+ separate disk transactions:** `perform_restore_with_progress` does not start an outer transaction; `restore_manga_tx` opens `BEGIN IMMEDIATE ... COMMIT` **once per manga** (1,000–5,000 fsyncs!), plus autocommitted per-row writes in `user_settings::restore` (31 commits), `category::restore`, and `source::restore`.
2. **$O(M^2)$ full-table scans on `manga`:** `find_existing_manga` runs `WHERE m.url = ? AND m.source = ?` without preloading existing manga (and `manga` had no index), scanning $M(M+1)/2$ rows (~12.5M row scans for 5,000 manga).
3. **Unprepared & redundant chapter SQL:** `insert_new_chapters` prepares statements inside each manga call and inserts 100,000 single rows; `update_existing_chapters` calls unprepared `conn.execute(...)` 50,000 times; `restore_manga_history` re-queries ALL chapters and re-upserts history **already written by `insert_new_chapters`/`update_existing_chapters`**; `restore_tracking` queries `trackrecord` even when `manga.tracking.is_empty()`; `inserted.push((chapter_id, chapter.clone()))` deep-clones 50,000 `BackupChapter`s even when `chapter.meta.is_empty()`.
4. **54,000+ N+1+M queries during Backup Export:** `backup/handlers/manga.rs:188,359-384` runs 1 `mangameta`, 1 `chapter`, **50,000 individual `chaptermeta`**, 1 `category`, and 1 `trackrecord` query per manga/chapter.
5. **Whole-library deep clone on Export + blocking gzip/protobuf on Tokio worker:** `encode_raw` calls `backup.clone()` (duplicating 50k chapters in RAM) and runs `GzEncoder`/`GzDecoder` synchronously on Tokio threads.

#### Before
```rust
// rust/core/src/backup/handlers/manga.rs:1120-1153
async fn restore_manga_tx(...) -> Result<()> {
    let started_tx = conn.is_autocommit()?;
    if started_tx {
        conn.execute_batch("BEGIN IMMEDIATE").await?;
    }
    let result = restore_inner(...).await;
    if started_tx {
        match result {
            Ok(()) => conn.execute_batch("COMMIT").await?,
            Err(err) => { let _ = conn.execute_batch("ROLLBACK").await; return Err(err); }
        }
    }
    result
}
// rust/core/src/backup/handlers/manga.rs:774, 994-996
inserted.push((chapter_id, chapter.clone()));
...
if sync_mode == SyncRestoreMode::None && flags.include_history {
    restore_manga_history(conn, user_id, manga_id, &history_map).await?;
}
// rust/core/src/backup/mod.rs:145-149
pub fn encode_raw(backup: &Backup) -> Result<Vec<u8>> {
    backup.validate()?;
    let mut normalized = backup.clone();
    normalize(&mut normalized);
    Ok(normalized.encode_to_vec())
}
```

#### After
```rust
// 1. Outer transaction + SAVEPOINT per manga + preloaded existing-manga HashMap in restore:
pub async fn restore_mangas_batched(
    conn: &Connection,
    user_id: i64,
    mangas: &[BackupManga],
    flags: RestoreFlags,
) -> Result<()> {
    conn.execute_batch("BEGIN IMMEDIATE").await?;
    let res: Result<()> = async {
        let mut existing = preload_existing_manga(conn, user_id).await?;
        let mut stmts = RestoreStatements::prepare(conn).await?;
        for manga in mangas {
            conn.execute_batch("SAVEPOINT sp_manga").await?;
            match restore_single_manga(conn, user_id, manga, flags, &mut existing, &mut stmts).await {
                Ok(()) => conn.execute_batch("RELEASE SAVEPOINT sp_manga").await?,
                Err(err) => {
                    let _ = conn.execute_batch("ROLLBACK TO SAVEPOINT sp_manga; RELEASE SAVEPOINT sp_manga").await;
                    record_restore_error(err);
                }
            }
        }
        Ok(())
    }.await;
    match res {
        Ok(()) => conn.execute_batch("COMMIT").await?,
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK").await;
            return Err(err);
        }
    }
    Ok(())
}

// 2. Borrowed meta refs + multi-row batch insert (chunks of 64 chapters) + skip already-written history:
let mut chapters_with_meta: Vec<(i32, &BackupChapter)> = Vec::new();
for chunk in to_insert.chunks(64) {
    let ids = insert_chapter_batch(conn, manga_id, chunk).await?;
    insert_chapter_user_batch(conn, user_id, &ids, chunk, &history_map).await?;
    if flags.include_client_data {
        for (id, ch) in ids.into_iter().zip(chunk.iter().copied()) {
            if !ch.meta.is_empty() {
                chapters_with_meta.push((id, ch));
            }
        }
    }
}
if flags.include_tracking && !keep_local && !manga.tracking.is_empty() {
    restore_tracking_prepared(&mut stmts, user_id, manga_id, &manga.tracking).await?;
}

// 3. Bulk export in 6 queries instead of 54,000+:
let manga_metas = load_all_manga_metas(conn, user_id).await?;
let chapters_by_manga = load_all_chapters_for_user(conn, user_id).await?;
let chapter_metas = load_all_chapter_metas(conn, user_id).await?;
let categories_by_manga = load_all_manga_categories(conn, user_id).await?;
let tracks_by_manga = load_all_tracks_for_user(conn, user_id).await?;

// 4. Zero-clone owned encode + spawn_blocking gzip/prost:
pub fn encode_owned(mut backup: Backup) -> Result<Vec<u8>> {
    backup.validate()?;
    normalize(&mut backup);
    let raw = backup.encode_to_vec();
    let mut encoder = GzEncoder::new(Vec::with_capacity(raw.len() / 3), Compression::default());
    encoder.write_all(&raw)?;
    Ok(encoder.finish()?)
}
```

#### Benchmark & Verification Harness
```rust
// Benchmark against a synthetic 1,000-manga / 50,000-chapter .tachibk in temp dir:
// cargo test --release --manifest-path rust/core/Cargo.toml bench_backup_roundtrip -- --ignored --nocapture
#[tokio::test]
#[ignore]
async fn bench_backup_roundtrip() {
    let backup = synthetic_backup(1_000, 50);
    let t0 = Instant::now();
    let bytes = tokio::task::spawn_blocking(move || backup::encode_owned(backup))
        .await.expect("join").expect("encode");
    eprintln!("encode 50k chapters: {:?} ({} KB)", t0.elapsed(), bytes.len() / 1024);

    let (_dir, db) = temp_db().await;
    let conn = db::connect(&db).await.expect("connect");
    let t1 = Instant::now();
    backup::import::restore_bytes(&conn, 1, &bytes, RestoreFlags::all()).await.expect("restore");
    eprintln!("restore 50k chapters: {:?}", t1.elapsed());

    let t2 = Instant::now();
    let exported = backup::export::create_backup_bytes(&conn, 1, ExportFlags::all()).await.expect("export");
    eprintln!("export 50k chapters: {:?} ({} KB)", t2.elapsed(), exported.len() / 1024);
}
```
Also run the existing live/shadow tests: `cargo test --release --manifest-path rust/core/Cargo.toml --test backup_shadow -- --ignored`.

---

### #3. Offload All Blocking CPU/JIT/Crypto/FS/ZIP Work Off Tokio Async Worker Threads
- **Category:** Concurrency / Tail Latency | **Impact:** Critical | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/source/wasm.rs:203-224` (Cranelift JIT + `std::fs::read` **under `std::sync::Mutex`**)
  - `rust/core/src/user/code.rs:147, 179, 224, 345, 441` & `rust/core/src/graphql/api_user/user_mutation.rs:222, 495, 498` (8 `bcrypt` cost-12 sites, two inside open DB transactions!)
  - `rust/core/src/pages/page.rs:49, 60, 93-109` & `rust/core/src/pages/thumbnail.rs:74-112` & `rust/core/src/pages/thumbnail_file.rs:18-49`
  - `rust/core/src/rest/download.rs:47, 50` & `rust/core/src/chapter/ops.rs:1117-1119` (`delete_files` **inside `BEGIN IMMEDIATE`**!)
  - `rust/core/src/download/provider.rs:136, 142, 200-248`
  - `rust/core/src/backup/import.rs:107-109`, `rust/core/src/backup/export.rs:35`
  - `rust/core/src/webui/client.rs:264-307`, `rust/core/src/server/unmatched.rs:236-240`
  - `rust/core/src/graphql/http.rs:371, 484`, `rust/core/src/graphql/api_user/webview_mutation.rs:40`, `rust/core/src/h2migrate/mod.rs:98-100` (`Command::new("java").output()`)

#### Kotlin/Java Carryover Diagnosis
Kotlin/Javalin runs handlers on a 200-thread Jetty pool and `Dispatchers.IO` (64+ threads), so calling blocking `File`, `ZipFile`, `BCrypt`, or `Process` directly works without starving the server. Tokio defaults to **1 worker thread per CPU core** (e.g. 4–8 threads) and explicitly requires every blocking operation >10–100 µs to run on `tokio::task::spawn_blocking`. Right now, `spawn_blocking` is called in only 3 files across the entire 71k-LOC codebase! A single `Component::new` (Cranelift JIT: 100 ms–2 s), `bcrypt::verify` loop (200 ms × N codes), or `ZipWriter` of a 50 MB CBZ stalls an entire Tokio worker thread and every GraphQL/WebSocket/HTTP connection parked on it. Worse, `user/code.rs:147,179` computes bcrypt *after `BEGIN`* and `chapter/ops.rs:1117` calls `fs::remove_dir_all` *inside `BEGIN IMMEDIATE`*, holding the single SQLite write lock during slow CPU/FS work.

#### Before
```rust
// rust/core/src/source/wasm.rs:203-214
fn component(&self, path: &Path) -> Result<Component, SourceError> {
    let mut components = self.components.lock().map_err(|_| other("component cache poisoned"))?;
    if let Some(component) = components.get(path) {
        return Ok(component.clone());
    }
    let bytes = std::fs::read(path).map_err(other)?;
    let component = Component::new(&self.engine, bytes).map_err(other)?;
    components.insert(path.to_path_buf(), component.clone());
    drop(components);
    Ok(component)
}

// rust/core/src/user/code.rs:140-148
conn.execute("UPDATE usercode SET consumed_at = ?1 WHERE ...", (now, user_id)).await?;
let code = generate_code();
let hash = bcrypt::encrypt_password(&code)?;

// rust/core/src/user/code.rs:439-447
while let Some(row) = rows.next().await? {
    let hash = row.get::<String>(2)?;
    if bcrypt::verify(&hash, code) {
        return Ok(Some(CodeMatch { ... }));
    }
}
```

#### After
```rust
// 1. Non-blocking WasmHost::component (release lock before spawn_blocking):
async fn component(&self, path: &Path) -> Result<Component, SourceError> {
    if let Some(component) = self
        .components
        .lock()
        .map_err(|_| other("component cache poisoned"))?
        .get(path)
        .cloned()
    {
        return Ok(component);
    }
    let engine = self.engine.clone();
    let owned_path = path.to_path_buf();
    let component = tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&owned_path).map_err(other)?;
        Component::new(&engine, bytes).map_err(other)
    })
    .await
    .map_err(other)??;
    self.components
        .lock()
        .map_err(|_| other("component cache poisoned"))?
        .insert(path.to_path_buf(), component.clone());
    Ok(component)
}

// 2. Async bcrypt helpers in rust/core/src/user/bcrypt.rs:
pub async fn encrypt_password_async(password: String) -> Result<String, bcrypt::BcryptError> {
    tokio::task::spawn_blocking(move || encrypt_password(&password))
        .await
        .map_err(|_| bcrypt::BcryptError::InvalidCost(String::new()))?
}

pub async fn verify_async(hash: String, password: String) -> bool {
    tokio::task::spawn_blocking(move || verify(&hash, &password))
        .await
        .unwrap_or(false)
}

// 3. Compute bcrypt BEFORE BEGIN in user/code.rs:
let code = generate_code();
let hash = bcrypt::encrypt_password_async(code.clone()).await?;
conn.execute_batch("BEGIN IMMEDIATE").await?;
// ... INSERT with precomputed hash ...

// 4. In chapter/ops.rs:1117, commit DB transaction BEFORE spawning blocking delete_files:
conn.execute_batch("COMMIT").await?;
tokio::task::spawn_blocking(move || {
    for (manga_id, chapter_id) in deleted {
        let _ = delete_files(manga_id, chapter_id);
    }
}).await.map_err(Error::Join)?;
```

#### Benchmark & Verification Harness
```rust
// Measure Tokio runtime stall under load via a background 5 ms heartbeat probe:
#[tokio::test]
async fn tokio_heartbeat_never_stalls_during_bcrypt_and_page_load() {
    let max_jitter = Arc::new(AtomicU64::new(0));
    let probe = Arc::clone(&max_jitter);
    let handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(5));
        let mut last = Instant::now();
        for _ in 0..100 {
            interval.tick().await;
            let elapsed_ms = last.elapsed().as_millis() as u64;
            probe.fetch_max(elapsed_ms.saturating_sub(5), Ordering::Relaxed);
            last = Instant::now();
        }
    });
    let _ = bcrypt::encrypt_password_async("secret".to_owned()).await;
    handle.await.expect("probe");
    assert!(max_jitter.load(Ordering::Relaxed) < 25, "worker stalled >25ms");
}
```
Also verify with `tokio-console` (enabled behind a temporary dev feature) that `busy_duration` on async polls stays < 1 ms.

---

### #4. Release Build Profile (`[profile.release]`), Unified Cargo Workspace, & `wasmtime` Feature Trim
- **Category:** Build / Runtime / Binary Size | **Impact:** High | **Effort:** Trivial–Low | **Status:** Drop-in
- **Locations:**
  - `rust/app/Cargo.toml:1-39` (zero `[profile.release]`!)
  - `rust/core/Cargo.toml:41, 67` (`wasmtime = "51.0.1"` default features; empty `[workspace]`)
  - `rust/source-api/Cargo.toml:35` (empty `[workspace]`)
  - `rust/Cargo.toml` (new unified workspace root)

#### Kotlin/Java Carryover Diagnosis
1. **No `[profile.release]`:** Cargo defaults to `lto = false`, `codegen-units = 16`, `strip = "none"`, `panic = "unwind"`. Across `suwayomi-server` → `suwayomi-core` → `suwayomi-source-api` → `axum`/`async-graphql`/`turso`, cross-crate inlining is completely disabled and debug symbols remain in the shipped binary.
2. **3 disconnected `[workspace]` manifests & 3 divergent `Cargo.lock` files:** `app/Cargo.lock` (577 pkgs), `core/Cargo.lock` (578 pkgs — drifted!), and `source-api/Cargo.lock` (37 pkgs). Running `cargo test` in `core` and `cargo build` in `app` compiles 577 crates twice, doubles `D:\cargo-target` disk usage, and duplicates `[lints]` 3 times.
3. **`wasmtime = "51.0.1"` with all default features:** Pulls **55 crates** including `wat`, `wast 264` (duplicate of `wast 35`), `wasmtime-internal-jit-debug`, `gimli 0.33` (duplicate `hashbrown 0.16`), `fxprof-processed-profile`, `addr2line`, `coredump`, `gc`, `threads`, and `wasmtime-internal-cache` (which pulls C `zstd-sys` and duplicate `sha2 0.10.9`!). `wasm.rs` only uses `async`, `component-model`, `cranelift`, `runtime`, `std` (plus `cache` ONLY if adopting #13's disk cache — otherwise omit `cache` too).

#### Before
```toml
# rust/app/Cargo.toml:12-18 (no [profile.release], empty [workspace])
[dependencies]
axum = "0.8"
suwayomi-core = { version = "0.1.0", path = "../core" }
tokio = { version = "1", features = ["io-util", "macros", "net", "rt-multi-thread", "signal", "time"] }

[workspace]

# rust/core/Cargo.toml:41
wasmtime = "51.0.1"
```

#### After
```toml
# New rust/Cargo.toml (unified workspace root; delete empty [workspace] from app/core/source-api):
[workspace]
members = ["app", "core", "source-api"]
resolver = "3"

[workspace.lints.rust]
unsafe_code = "forbid"

[workspace.lints.clippy]
unwrap_used = "deny"
expect_used = "deny"
todo = "deny"
unimplemented = "deny"
panic = "deny"
str_to_string = "warn"
use_self = "warn"
derive_partial_eq_without_eq = "warn"
clone_on_ref_ptr = "warn"
branches_sharing_code = "warn"
or_fun_call = "warn"
significant_drop_in_scrutinee = "warn"
unused_peekable = "warn"
redundant_clone = "warn"
pedantic = { level = "warn", priority = -1 }
missing_errors_doc = "allow"
missing_panics_doc = "allow"

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = "symbols"
panic = "abort"

# In rust/core/Cargo.toml (keep "cache" only if enabling Wasmtime disk cache in #13):
wasmtime = { version = "51.0.1", default-features = false, features = ["async", "component-model", "cranelift", "runtime", "std", "pooling-allocator", "cache"] }
```
*(Note: Verify before setting `panic = "abort"` that neither `async-graphql` nor `wasmtime` tests rely on `std::panic::catch_unwind`; if any dependency catches unwinds at runtime, omit `panic = "abort"` and keep `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`.)*

#### Benchmark & Verification Harness
```powershell
# Measure binary size, clean build time, and replay throughput before & after:
Measure-Command { cargo build --release --manifest-path rust/Cargo.toml -p suwayomi-server }
(Get-Item D:\cargo-target\release\suwayomi-server.exe).Length / 1MB
cargo tree --manifest-path rust/Cargo.toml -d | Measure-Object -Line
cargo test --manifest-path rust/Cargo.toml
```

---

### #5. Library Updater: Stop 10k Clones/sec Under Mutex, Cut ~25k Redundant SQL Queries, & Fix O(N²) Tracker Scans
- **Category:** Concurrency / Database / Memory | **Impact:** Critical | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/update/updater.rs:58-86, 188-194, 294-301, 339-363, 426-430, 493-502, 539-655`
  - `rust/core/src/update/model.rs:71-91`
  - `rust/core/src/update/filter.rs:145-168`

#### Kotlin/Java Carryover Diagnosis
During a library update on 5,000 manga (lasting 10–30 minutes), the Kotlin `Updater` port hits four compounding bottlenecks:
1. **10,000–13,000 deep `Manga` clones per second with 0 subscribers:** Every 1 s tick calls `emit_status(immediate = true)` while holding `Mutex<UpdaterState>`. It builds `status_deprecated` even when `inner.status_tx.receiver_count() == 0`, cloning every `UpdateJob` (5,000 `Manga` structs with descriptions, URLs, genres) into a temporary `Vec`, then `UpdateStatus::from_jobs` clones every `job.manga` a **second time**, plus clones `update_status_skipped_mangas` — all immediately dropped! `run_auto_update_task` line 428 also calls `self.status().is_running`, cloning the entire 5,000-manga state just to read a `bool`.
2. **~25,000 redundant DB queries per 5,000-manga update:** `process_job` calls `should_update_manga` → `load_skip_rules` (**4 `SELECT` queries per manga** = 20,000 queries for a boolean already fetched once before enqueueing!), and `update_manga_and_chapters` runs `SELECT source FROM manga WHERE id = ?` per manga (5,000 more queries) even though `job.manga.source_id` is already in memory.
3. **$O(N^2)$ `tracker` scans under global `Mutex`:** `is_running()` and `finished_jobs` linearly scan all 5,000 entries on every job completion and tick; `add_mangas_to_queue` acquires `lock_state` 5,000 times inside `get_or_create_source_channel`.
4. **Unicode iterator overhead in `filter.rs::compare_ignore_case`:** Runs `to_uppercase().next()` + `to_lowercase().next()` without an ASCII fast path.

#### Before
```rust
// rust/core/src/update/updater.rs:58-73, 493-502
fn is_running(&self) -> bool {
    self.tracker.values().any(|job| matches!(job.status, JobStatus::Pending | JobStatus::Running))
}
fn status_deprecated(&self, running: Option<bool>) -> UpdateStatus {
    let jobs: Vec<UpdateJob> = self.tracker.values().cloned().collect();
    let is_running = running.unwrap_or_else(|| self.is_running());
    UpdateStatus::from_jobs(
        self.update_status_categories.clone(),
        &jobs,
        self.update_status_skipped_mangas.clone(),
        is_running,
    )
}
// inside emit_status:
if immediate {
    let status = state.status_deprecated(is_running);
    let updates = state.pending_updates(is_running, false);
    state.manga_updates.clear();
    state.category_updates.clear();
    drop(state);
    let _ = inner.status_tx.send(status);
    let _ = inner.updates_tx.send(updates);
    return;
}
// rust/core/src/update/updater.rs:575-587
async fn should_update_manga(conn: &Connection, job: &UpdateJob) -> bool {
    if !job.manga.initialized { return true; }
    match job.user_id {
        Some(user_id) => load_skip_rules(conn, user_id).await.is_ok_and(|rules| rules.update_mangas),
        None => any_user_wants_manga_update(conn, job.manga.id).await.unwrap_or(false),
    }
}
```

#### After
```rust
// 1. O(1) counters in UpdaterState + zero-alloc subscriber check in emit_status:
struct UpdaterState {
    tracker: HashMap<i32, UpdateJob>,
    active_jobs: usize,
    finished_jobs: usize,
    // ...
}

impl UpdaterState {
    fn set_job(&mut self, job: UpdateJob) {
        if let Some(prev) = self.tracker.insert(job.manga.id, job) {
            self.adjust_counters(prev.status, -1);
        }
        if let Some(cur) = self.tracker.get(&manga_id) {
            self.adjust_counters(cur.status, 1);
        }
    }

    fn is_running(&self) -> bool {
        self.active_jobs > 0
    }
}

// Inside emit_status(immediate = true):
let has_deprecated_subs = inner.status_tx.receiver_count() > 0;
let has_updates_subs = inner.updates_tx.receiver_count() > 0;
let status = has_deprecated_subs.then(|| state.status_deprecated_direct(is_running));
let updates = has_updates_subs.then(|| state.take_pending_updates(is_running, false));
if !has_updates_subs {
    state.manga_updates.clear();
    state.category_updates.clear();
}
drop(state);
if let Some(status) = status {
    let _ = inner.status_tx.send(status);
}
if let Some(updates) = updates {
    let _ = inner.updates_tx.send(updates);
}

// 2. Precompute update_manga flag once per batch & carry it on internal WorkerJob:
struct WorkerJob {
    job: UpdateJob,
    should_update_manga: bool,
    source_id: i64,
}
// For manual update: already have `rules.update_mangas` from line 306.
// For auto update: 1 bulk query:
//   SELECT DISTINCT mu.manga FROM mangauser mu
//   LEFT JOIN usersettings us ON us.user_id = mu.user_id AND us.key = 'updateMangas'
//   WHERE mu.in_library = 1 AND COALESCE(us.value, 'true') = 'true'
// Pass `source_id` directly to `update_manga_and_chapters_with_source(...)` (0 extra SELECTs).
```

#### Benchmark & Verification Harness
```rust
// Micro-benchmark 5,000-job status tick & enqueue in rust/core/src/update/tests.rs:
#[test]
fn bench_updater_5000_jobs_tick() {
    let mut state = UpdaterState::default();
    for id in 0..5_000 {
        state.set_job(synthetic_job(id));
    }
    let t0 = Instant::now();
    for _ in 0..60 {
        assert!(state.is_running());
    }
    eprintln!("60x is_running + tick on 5k jobs: {:?}", t0.elapsed());
}
```
Count SQL statements executed during an automated update test of 200 mock manga (before: ~1,000+ queries; after: <20 queries outside chapter diffs).

---

### #6. Reading & Thumbnail Hot Path: Single-Open Cached CBZ, Eliminate Quadruple Dir-Scan, Write-Then-Read & Triple `spawn_blocking`
- **Category:** I/O / Concurrency / Memory | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/pages/thumbnail.rs:74-112`, `rust/core/src/pages/thumbnail_file.rs:18-49`
  - `rust/core/src/pages/chapter_files.rs:51-68, 117-146`, `rust/core/src/pages/page.rs:46-61, 87-110`, `rust/core/src/local/loader.rs:47-84`
  - `rust/core/src/storage/image_response.rs:10-12, 92-108, 184-192, 227-248`
  - `rust/core/src/pages/cache.rs:16-21, 105-182`
  - `rust/core/src/pages/store.rs:30-100`

#### Kotlin/Java Carryover Diagnosis
Reading pages and loading library cover grids are the two hottest paths in Suwayomi, and they carry five classic Java `File`/`InputStream`/`ZipFile` inefficiencies:
1. **Quadruple directory scan + double full-file read on every cover (`thumbnail.rs:101-110`):** `refresh_download` scans `thumbnails/` once, then calls `cached_image` which scans twice more and reads the entire cover into `Vec<u8>` **and throws it away!** Then `downloaded_image` scans a 4th time and reads the exact same file from disk a 2nd time — synchronously on Tokio threads.
2. **Write-then-immediately-read-back (`image_response.rs:184-192, 231-247`):** Direct Java `InputStream`-consumption carryover. After writing `body` to disk via `save_image`, `save_and_read` calls `fs::read(&actual_path)` to load the exact same bytes back into a brand-new multi-MB `Vec<u8>`.
3. **Rare-format-first extension probe (`image_response.rs:10-12`):** `KNOWN_EXTENSIONS` checks `avif`, `gif`, `heif` *before* `jpg`, `png`, `webp`, wasting 3–6 `stat()` syscalls + 4–7 `format!` allocations per hit, then running a full `fs::read_dir` over 5,000 thumbnails on miss.
4. **Double ZIP open + central directory re-parse on every CBZ page (`chapter_files.rs:51-68`, `page.rs:100-110`):** Opens `.cbz` and parses the ZIP central directory **twice per page** (80 full central-directory parses + 40 full name sorts for a 40-page chapter!) with `Vec::new()` (no `with_capacity(entry.size())`) directly on Tokio async workers.
5. **3 sequential `spawn_blocking` hops on cache hit + unconditional multi-MB `Vec<u8>` clones (`pages/cache.rs:105-182`)** + 3 sequential DB queries (`manga`, `chapter`, `page` with `ORDER BY "index" OFFSET`).

#### Before
```rust
// rust/core/src/pages/thumbnail.rs:101-110
if in_library && manga.source != LOCAL_SOURCE_ID {
    thumbnails.refresh_download(&manga, stale_before).await?;
    return match thumbnails.downloaded_image(manga_id) {
        Err(Error::MissingThumbnail) => {
            thumbnails.download(&manga).await?;
            thumbnails.downloaded_image(manga_id)
        }
        result => result,
    };
}
// rust/core/src/storage/image_response.rs:10-12, 184-192
const KNOWN_EXTENSIONS: &[&str] = &[
    "avif", "gif", "heif", "jpg", "jxl", "png", "webp", "jpeg", "tmp",
];
fn save_and_read(file_path: &str, body: &[u8], content_type: Option<&str>) -> StorageResult<(Vec<u8>, String)> {
    let (actual_path, mime) = save_image(file_path, body, content_type).map_err(Error::Message)?;
    let bytes = fs::read(&actual_path)?;
    Ok((bytes, mime))
}
// rust/core/src/pages/chapter_files.rs:51-68
pub fn get_image(&self, index: i32) -> Result<(Vec<u8>, String), Error> {
    let names = self.image_names()?;
    ...
    let (bytes, extension) = match self {
        Self::Folder(dir) => (fs::read(Path::new(dir).join(name)).map_err(|error| io_error(&error)), file_extension(name)),
        Self::Archive(cbz) => (read_entry(cbz, name), zip_extension(name)),
    };
    Ok((bytes?, mime_or_image_fallback(extension)))
}
```

#### After
```rust
// 1. Frequency-ordered extension probing with single reusable String buffer:
const KNOWN_EXTENSIONS: &[&str] = &[
    "jpg", "png", "webp", "jpeg", "gif", "avif", "jxl", "heif", "tmp",
];

pub fn find_file_name_starting_with(directory_path: &str, file_name: &str) -> Option<String> {
    let mut candidate = String::with_capacity(directory_path.len() + file_name.len() + 8);
    candidate.push_str(directory_path);
    candidate.push('/');
    candidate.push_str(file_name);
    candidate.push('.');
    let prefix_len = candidate.len();
    for extension in KNOWN_EXTENSIONS {
        candidate.truncate(prefix_len);
        candidate.push_str(extension);
        if Path::new(&candidate).is_file() {
            return Some(candidate);
        }
    }
    scan_dir_fallback(directory_path, file_name)
}

// 2. Return owned bytes directly after save_image (zero disk read-back!):
fn save_and_return(file_path: &str, body: Vec<u8>, content_type: Option<&str>) -> StorageResult<(Vec<u8>, String)> {
    let (_actual_path, mime) = save_image(file_path, &body, content_type).map_err(Error::Message)?;
    Ok((body, mime))
}

// 3. Single-pass thumbnail fetch (1 probe + 1 read instead of 4 probes + 2 reads):
if in_library && manga.source != LOCAL_SOURCE_ID {
    if let Some(image) = thumbnails.refresh_or_read_download(&manga, stale_before).await? {
        return Ok(image);
    }
    return thumbnails.download_and_return(&manga).await;
}

// 4. Cached sorted CBZ index + single ZipArchive open + pre-allocated read buffer:
pub fn read_cbz_page_indexed(cbz: &Path, position: usize) -> Result<(Vec<u8>, String), Error> {
    let file = fs::File::open(cbz).map_err(|e| io_error(&e))?;
    let meta = file.metadata().map_err(|e| io_error(&e))?;
    let stamp = (meta.len(), meta.modified().ok());
    let mut archive = zip::ZipArchive::new(file).map_err(|e| Error::Storage(e.to_string()))?;
    let (zip_idx, name) = cached_sorted_entries(cbz, stamp, &mut archive)?
        .get(position)
        .cloned()
        .ok_or(Error::Invalid("image index out of bounds"))?;
    let mut entry = archive.by_index(zip_idx).map_err(|e| Error::Storage(e.to_string()))?;
    let cap = usize::try_from(entry.size()).unwrap_or(0).min(64 * 1024 * 1024);
    let mut bytes = Vec::with_capacity(cap);
    std::io::Read::read_to_end(&mut entry, &mut bytes).map_err(|e| io_error(&e))?;
    Ok((bytes, mime_or_image_fallback(zip_extension(&name))))
}

// 5. Collapse pages/cache.rs 3 spawn_blocking hops into 1 + skip clone when 0 waiters:
let fast_hit = tokio::task::spawn_blocking(move || read_if_fresh(&dir, &name, stale_before))
    .await
    .map_err(|e| Error::Storage(e.to_string()))??;
if let Some(image) = fast_hit {
    return Ok(image);
}
```

#### Benchmark & Verification Harness
```rust
// Benchmark sequential read of all 40 pages of a 40 MB CBZ + 200 thumbnail cache hits:
#[test]
fn bench_cbz_40_pages_read() {
    let cbz = create_test_cbz(40, 256 * 1024);
    let t0 = Instant::now();
    for i in 0..40 {
        let (bytes, _) = read_cbz_page_indexed(cbz.path(), i).expect("page");
        assert_eq!(bytes.len(), 256 * 1024);
    }
    eprintln!("40 CBZ pages: {:?}", t0.elapsed());
}
```

---

### #7. Chapter Downloader: `Stored` CBZ, Eliminate Double Page Write, Atomic Move, Batched Queue SQL & Bounded Parallel Pages
- **Category:** CPU / I/O / Database / Concurrency | **Impact:** High | **Effort:** Medium | **Status:** Drop-in *(note: check if any replay test hashes CBZ bytes before changing `Deflated` → `Stored`)*
- **Locations:**
  - `rust/core/src/download/provider.rs:71-103, 122-155, 199-251`
  - `rust/core/src/download/manager.rs:80-137, 268-309, 321-486, 602-620`
  - `rust/core/src/download/downloader.rs:96-205, 256-261`

#### Kotlin/Java Carryover Diagnosis
1. **Deflate-compressing JPEGs/WebPs/PNGs (`provider.rs:71-103`):** `create_cbz_from_dir` runs software `CompressionMethod::Deflated` on already-compressed manga images into an **unbuffered** `std::fs::File`, reading every full image into RAM via `fs::read` — burning 1–3 s of CPU per chapter for <1% compression!
2. **Double disk write + read-back per page (`provider.rs:214-232`):** `get_page_image` already writes the page into `paths.cache_dir` and reads it back; line 223 immediately calls `save_image(&target_base, &bytes, ...)` to the **exact same `paths.cache_dir`**! Then for folder downloads, `copy_dir_recursive` copies every byte to `download_dir` and deletes `cache_dir` instead of O(1) `fs::rename`.
3. **Sequential 1-page-at-a-time downloads (`provider.rs:206-226`):** 40 sequential HTTP RTTs + 80 redundant `manga`/`chapter` SQL queries + 80 dir scans per 40-page chapter.
4. **N+1 autocommitted SQL & $O(Q \cdot N)$ queue scan (`manager.rs:322-486`):** Enqueuing 1,000 chapters executes **4,000+ individual autocommitted SQL statements** plus nested `queue.iter_mut().find(...)` under the queue mutex! `mark_chapter_downloaded` (`downloader.rs:177-205`) runs `SELECT` + $U$ `UPDATE`s instead of 1 `UPDATE`.
5. **Triple lock + full-queue clone on every page tick (`downloader.rs:256-261`, `manager.rs:95-116`):** Locks `queue` 3× and `pending_updates` 3× per page, allocates a `HashSet` for 1 item, clones the entire queue even when `status_tx.receiver_count() == 0`, and synchronously writes queue JSON to disk on Tokio workers.

#### Before
```rust
// rust/core/src/download/provider.rs:71-103, 214-249
let output_file = File::create(cbz_path)?;
let mut writer = ZipWriter::new(output_file);
let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
for name in entries {
    let data = fs::read(cache_dir.join(&name))?;
    writer.start_file(name, options)...?;
    writer.write_all(&data)?;
}
...
let (bytes, mime) = get_page_image(page_ctx, i64::from(manga_id), i64::from(chapter_id), page_num, None).await?;
let target_base = format!("{}/{file_name}", paths.cache_dir);
save_image(&target_base, &bytes, Some(&mime)).map_err(Error::Io)?;
...
if download_as_cbz {
    create_cbz_from_dir(cache_dir, Path::new(&paths.cbz))?;
} else {
    copy_dir_recursive(cache_dir, Path::new(&paths.download_dir))?;
}
```

#### After
```rust
// 1. Streaming, buffered, CompressionMethod::Stored CBZ builder (inside spawn_blocking):
fn create_cbz_from_dir_fast(cache_dir: &Path, cbz_path: &Path) -> Result<(), Error> {
    let file = File::create(cbz_path)?;
    let mut writer = ZipWriter::new(std::io::BufWriter::with_capacity(64 * 1024, file));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for name in sorted_entry_names(cache_dir)? {
        let opts = if name.eq_ignore_ascii_case("ComicInfo.xml") { deflated } else { stored };
        writer.start_file(&name, opts).map_err(zip_err)?;
        let mut src = File::open(cache_dir.join(&name))?;
        std::io::copy(&mut src, &mut writer)?;
    }
    writer.finish().map_err(zip_err)?;
    Ok(())
}

// 2. Atomic rename with cross-device fallback for folder downloads:
fn move_dir_or_copy(src: &Path, dst: &Path) -> Result<(), Error> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_dir_recursive(src, dst)?;
            fs::remove_dir_all(src)?;
            Ok(())
        }
    }
}

// 3. Bounded concurrent page downloads (concurrency = 3) with preloaded chapter/pages & 1 write:
// Preload manga, chapter, and Vec<PageRow> once; scan cache_dir once into HashSet<String>.
// Use tokio::sync::Semaphore::new(3) + JoinSet to fetch missing pages concurrently and write once.

// 4. Batched enqueue transaction + O(1) HashMap dedup + subscriber-gated status emit:
// Wrap chapter_ids lookup (chunked IN (..500..)) and chapteruser UPSERTs in BEGIN IMMEDIATE..COMMIT.
// Build HashMap<i32, usize> of existing queue items before the loop.
// Guard build_status(state) with `if immediate && state.status_tx.receiver_count() > 0`.
// Use `std::mem::take(&mut *pending)` instead of clone + clear.
```

#### Benchmark & Verification Harness
```rust
// 1. Compare create_cbz_from_dir (Deflated vs Stored) on 40 x 500 KB JPEGs:
// Expected: ~1,500 ms -> ~25 ms (~60x faster), peak RAM ~20 MB -> ~128 KB.
// 2. Benchmark DownloadQueue::enqueue_for_user with 1,000 chapter IDs in temp_db():
// Expected: ~4,000 SQL ops -> ~12 SQL ops (<30 ms).
```

---

### #8. GraphQL Hot Path: Eliminate 4-Query Pagination, Direct JSON Serialization (Zero `Value` DOM), & Request-Scoped DB Connection
- **Category:** Database / Memory / CPU | **Impact:** High | **Effort:** Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/graphql/http.rs:264, 340-343, 545, 627-644`
  - `rust/core/src/graphql/ws.rs:266, 341-344`
  - `rust/core/src/graphql/errors.rs:82-107`
  - `rust/core/src/graphql/api_manga/{manga_query.rs:455-497, chapter_query.rs:394-436}` (plus `category_query`, `meta_query`, `api_source/mod.rs`, `track_query`, `user_query`)
  - `rust/core/src/graphql/loaders/chapter_data_loader.rs:109-209` & all 36 `db::connect(&self.db)` calls across `graphql/loaders/*.rs`

#### Kotlin/Java Carryover Diagnosis
1. **Double JSON DOM serialization on every response (`graphql/http.rs:627-644`, `ws.rs:342`):** `json_response` converts every `async_graphql::Response` into a full `serde_json::Value` tree (using `IndexMap`!), checks if `"errors"` exists, and calls `json.to_string()`. For a 5,000-manga library response (5–15 MB JSON), this allocates hundreds of thousands of heap nodes and doubles serialization CPU + peak RAM — even though 99.9% of responses have `errors.is_empty()`!
2. **Double GraphQL AST parse on every request (`graphql/errors.rs:82-107`):** `missing_variable_errors` runs `async_graphql::parser::parse_query(&request.query)` AND `serde_json::to_value(&request.variables)` before `schema.execute` parses the query a 2nd time!
3. **4 full filtered SQL queries per paginated list (`manga_query.rs`, `chapter_query.rs`, etc.):** Every GraphQL connection runs `COUNT(*)`, `ORDER BY ... LIMIT 1` (`first_key`), `ORDER BY <reversed> LIMIT 1` (`last_key`), AND the actual data query — sorting 50k rows 3 times even when the query is unpaginated (`first: None, last: None, offset: None`)!
4. **36+ fresh `db::connect` + `PRAGMA foreign_keys = ON` calls across DataLoaders + redundant `ChapterCountForMangaDataLoader`:** Opening a library page creates 6–12 brand-new Turso connections, runs 6–12 `PRAGMA` statements, and scans `chapter` twice (`ChapterFlagCountForMangaDataLoader` + `ChapterCountForMangaDataLoader`).

#### Before
```rust
// rust/core/src/graphql/http.rs:627-644
fn json_response<T: serde::Serialize>(value: &T) -> Response {
    let Ok(mut json) = serde_json::to_value(value) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    shape_errors(&mut json);
    if json.get("errors").is_some()
        && let Some(object) = json.as_object_mut()
        && object.get("data").is_some_and(serde_json::Value::is_null)
    {
        object.remove("data");
    }
    (StatusCode::OK, [(CONTENT_TYPE, "application/json")], json.to_string()).into_response()
}
// rust/core/src/graphql/api_manga/chapter_query.rs:425-434
let first_order = build_order_by_sql(specs, has_before_or_last, false);
let first_sql = format!("SELECT chapter.id FROM {from_clause}{where_sql} ORDER BY {first_order} LIMIT 1");
let first_key = query_single_i32(conn, &first_sql, base_params).await?;
let last_order = build_order_by_sql(specs, has_before_or_last, true);
let last_sql = format!("SELECT chapter.id FROM {from_clause}{where_sql} ORDER BY {last_order} LIMIT 1");
let last_key = query_single_i32(conn, &last_sql, base_params).await?;
```

#### After
```rust
// 1. Direct JSON fast path in graphql/http.rs (zero Value DOM when errors.is_empty()):
fn graphql_response_to_http(response: &async_graphql::Response) -> Response {
    if response.errors.is_empty() {
        return match serde_json::to_vec(response) {
            Ok(bytes) => (StatusCode::OK, [(CONTENT_TYPE, "application/json")], bytes).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
    }
    json_response(response)
}

// 2. Skip duplicate AST parse when query has no variables:
pub(crate) fn missing_variable_errors(request: &Request) -> Vec<ServerError> {
    if !request.query.contains('$') {
        return Vec::new();
    }
    // Check request.variables.contains_key(&name) directly instead of serde_json::to_value(&request.variables).
    // Even better: implement async_graphql::extensions::Extension::parse_query to reuse the parsed AST.
    ...
}

// 3. Unpaginated & LIMIT(n+1) fast path for GraphQL connections:
let unpaginated = first.is_none() && last.is_none() && before.is_none() && after.is_none() && offset.unwrap_or(0) == 0;
if unpaginated {
    // 1 query total! total_count = nodes.len(), has_next_page = false, has_previous_page = false.
} else if let Some(limit) = first && before.is_none() && after.is_none() && last.is_none() {
    // Fetch LIMIT (limit + 1) OFFSET offset -> eliminates BOTH first_key and last_key sort queries!
    // has_next_page = nodes.len() > limit; nodes.truncate(limit);
    // has_previous_page = offset.unwrap_or(0) > 0 && !nodes.is_empty();
}

// 4. Add total_count to MangaChapterStats in ChapterFlagCountForMangaDataLoader:
// SELECT chapter.manga,
//        COUNT(chapter.id),
//        SUM(CASE WHEN chapteruser.read = 0 OR chapteruser.read IS NULL THEN 1 ELSE 0 END),
//        SUM(CASE WHEN chapteruser.is_downloaded = 1 THEN 1 ELSE 0 END),
//        SUM(CASE WHEN chapteruser.bookmark = 1 THEN 1 ELSE 0 END)
// FROM ... GROUP BY chapter.manga
```

#### Benchmark & Verification Harness
```rust
// Execute full WebUI library GraphQL query on 2,000 seeded manga / 50,000 chapters:
// Measure wall latency + peak heap (via dhat-rs) before & after.
// Expected: ~4x fewer SQL queries, ~50% lower serialization CPU & peak RAM.
```
Verify 100% schema/response parity with `cargo test --manifest-path rust/core/Cargo.toml graphql` and `app replay`.

---

### #9. Per-Request HTTP Hot Path: Lock-Free `ServerConfig` & `SessionStore`, Zero-Clone Middleware, `Copy` `UserType` & JWT Session Cache
- **Category:** Concurrency / HTTP / Memory | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/config/mod.rs:150-214`
  - `rust/core/src/server/middleware.rs:18-92`, `rust/core/src/server/jetty.rs:8-18`, `rust/core/src/server/auth.rs:30-57`
  - `rust/core/src/server/session.rs:17-95`
  - `rust/core/src/user/jwt.rs:171-188, 221-234, 265-310`, `rust/core/src/user/role.rs:118-139`, `rust/core/src/graphql/auth.rs:26-38`

#### Kotlin/Java Carryover Diagnosis
**Every single HTTP request** (every thumbnail in a 200-item grid, every manga page, every JS/CSS asset, every GraphQL call) currently pays:
1. **`ServerConfig::get` (`config/mod.rs:150-190`):** Allocates `format!("{PREFIX}{key}")` even when `props` is empty, reparses `-D` overrides via `hocon::parse` on every read, acquires an exclusive `std::sync::Mutex`, clones `HoconValue`, and converts to `serde_json::Value`!
2. **`middleware::enforce` (`middleware.rs:18-55`):** Clones the **entire `HeaderMap`**, `path`, `query`, and formats `uri = "http://{host}{target}"` on every request; `jetty::is_ambiguous` allocates `path.to_ascii_uppercase()`; computes `deps.subpath()`, `auth_mode`, and `auth::basic_valid` (base64 decode + 2 config reads) **twice per request**!
3. **`SessionStore::with` (`session.rs:37-45`):** Acquires an exclusive global `Mutex` **3–4× per request** and runs `entries.retain(|_, e| e.last_seen.elapsed() < timeout)` (an O(S) scan calling `Instant::now()` per active session!) every single time.
4. **JWT & `UserType` (`jwt.rs:178-292`, `role.rs:118`):** In `UI_LOGIN` mode, every request opens a DB connection to query `SELECT session_version FROM useraccount WHERE id = ?`, rebuilds `DecodingKey` + `Validation`, deserializes into `serde_json::Value`, and `UserType::admin(1)` allocates a heap `Vec<UserRole>` on every request even in `AuthMode::None`!

#### Before
```rust
// rust/core/src/config/mod.rs:177-189
pub fn get(&self, key: &str) -> Option<HoconValue> {
    if let Some(raw) = self.props.get(&format!("{PREFIX}{key}")) {
        return Some(parse_internal(raw));
    }
    self.values.lock().ok()?.get(key).cloned()
}
// rust/core/src/server/jetty.rs:8-10
pub fn is_ambiguous(path: &str) -> bool {
    path.to_ascii_uppercase().contains("%2F")
}
// rust/core/src/server/middleware.rs:23-29
let info = RequestInfo {
    method: request.method().clone(),
    path: request.uri().path().to_owned(),
    query: request.uri().query().map(str::to_owned),
    headers: request.headers().clone(),
};
// rust/core/src/server/session.rs:37-44
fn with<T>(&self, action: impl FnOnce(&mut Entries) -> T) -> T {
    let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
    let timeout = self.idle_timeout;
    entries.retain(|_, entry| entry.last_seen.elapsed() < timeout);
    let result = action(&mut entries);
    drop(entries);
    result
}
```

#### After
```rust
// 1. Pre-stripped, pre-parsed RwLock/ArcSwap snapshot in ServerConfig:
struct ConfigSnapshot {
    hocon: IndexMap<String, HoconValue>,
    json: HashMap<String, Value>,
}
// Store `props: HashMap<String, (HoconValue, Value)>` with PREFIX already stripped at open().
// Add zero-alloc `pub fn get_bool(&self, key: &str) -> Option<bool>`, `get_i64`, `with_str`.
// Reads use `ArcSwap::load()` (wait-free, zero lock contention, zero format! allocation).

// 2. Zero-alloc is_ambiguous + borrow Request in middleware::enforce:
pub fn is_ambiguous(path: &str) -> bool {
    path.as_bytes().windows(3).any(|w| w.eq_ignore_ascii_case(b"%2f"))
}
// Extract only `is_ws: bool`, `origin: Option<HeaderValue>`, `method`, and `path` (or Cow) for finalize.
// Compute `uri` lazily only inside the 2 HTTP 400 error branches.
// Compute `auth_mode`, `subpath`, and `basic_valid` ONCE per request.

// 3. Lazy expiration + sharded DashMap (or RwLock + periodic 60s sweep) in SessionStore:
// Check single entry expiry on lookup; run full retain sweep at most once per 60s.

// 4. Copy bitmask roles/permissions + cached DecodingKey & session_version:
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoleMask(u8);
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PermissionMask(u16);
// Cache `session_version` per `user_id` in `RwLock<HashMap<i64, i64>>`, invalidated in `session::bump()`.
// Pre-build `DecodingKey` + `Validation` once and decode directly into typed `struct JwtClaims`.
```

#### Benchmark & Verification Harness
```powershell
# Load-test 10,000 concurrent GET /api/v1/about + thumbnail 304s against a scratch rootDir:
# (e.g. oha -n 10000 -c 64 http://127.0.0.1:4599/api/v1/about)
# Measure p50/p99 latency and RPS before & after.
```

---

### #10. Kotlin `util/` Hot Algorithms: Zero-Alloc Natural Sort (`lang.rs`) & Low-Alloc `ChapterRecognition` (`chapter.rs`)
- **Category:** Algorithm / Memory / CPU | **Impact:** High | **Effort:** Low | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/util/lang.rs:59-103, 127-189`
  - `rust/core/src/util/chapter.rs:62-73, 251-293, 303-367`
  - `rust/core/src/util/image.rs:85-113`

#### Kotlin/Java Carryover Diagnosis
These two pure-algorithm modules are verbatim Kotlin UTF-16/String translations sitting in the tightest inner loops of sorting and chapter sync:
1. **`compare_to_case_insensitive_natural_order` (`util/lang.rs:127-189`):** Allocates **two heap `Vec<u16>`s on EVERY comparator call** and calls `simple_lower` (`u16 -> char -> ToLowercase`) per character! Sorting 50,000 chapters ($O(N \log N) \approx 750,000$ comparisons) triggers **1.5 MILLION heap allocations** just to compare ASCII chapter/file names!
2. **`parse_chapter_number` (`util/chapter.rs:62-73, 251-367`):** Allocates **6–11 heap objects per chapter**:
   - `kotlin_lowercase` ALWAYS allocates `Vec<char>` + `String` (even for ASCII with no Greek `Σ`), and re-lowercases the same `manga_title` 1,000× for a 1,000-chapter manga!
   - `remove_unwanted` ALWAYS allocates two `Vec<u16>`s + `String::from_utf16_lossy` even for pure ASCII.
   - `check_for_decimal` allocates `String::from("0") + value` just to parse `".5"`, even though Rust's `str::parse::<f64>()` natively parses `".5"` with 0 allocations!
3. **`util/image.rs:106-108`:** Allocates `extension.to_ascii_lowercase()` on every filename check instead of `eq_ignore_ascii_case`.

#### Before
```rust
// rust/core/src/util/lang.rs:127-137
pub fn compare_to_case_insensitive_natural_order(left: &str, right: &str) -> i32 {
    let left: Vec<u16> = left.encode_utf16().collect();
    let right: Vec<u16> = right.encode_utf16().collect();
    let mut i = 0;
    let mut j = 0;
    while i < left.len() && j < right.len() { ... }
}
// rust/core/src/util/chapter.rs:62-66, 251-256, 303-309
fn kotlin_lowercase(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    ...
}
fn check_for_decimal(decimal: Option<&str>, alpha: Option<&str>) -> f64 {
    if let Some(value) = decimal {
        let mut text = String::from("0");
        text.push_str(value);
        return text.parse::<f64>().unwrap_or(0.0);
    }
    ...
}
```

#### After
```rust
// 1. Zero-allocation ASCII fast path + zero-allocation UTF-16 streaming fallback in util/lang.rs:
pub fn compare_to_case_insensitive_natural_order(left: &str, right: &str) -> i32 {
    if left.is_ascii() && right.is_ascii() {
        return compare_ascii_natural(left.as_bytes(), right.as_bytes());
    }
    compare_utf16_natural_streaming(left, right)
}

fn compare_ascii_natural(left: &[u8], right: &[u8]) -> i32 {
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        let (lb, rb) = (left[i], right[j]);
        let (ld, rd) = (lb.is_ascii_digit(), rb.is_ascii_digit());
        if ld && rd {
            let (l_end, l_nz) = scan_ascii_digits(left, i);
            let (r_end, r_nz) = scan_ascii_digits(right, j);
            let (l_sig, r_sig) = (&left[l_nz..l_end], &right[r_nz..r_end]);
            match l_sig.len().cmp(&r_sig.len()).then_with(|| l_sig.cmp(r_sig)) {
                std::cmp::Ordering::Equal => {}
                std::cmp::Ordering::Less => return -1,
                std::cmp::Ordering::Greater => return 1,
            }
            if l_end - i != r_end - j {
                return if (l_end - i) < (r_end - j) { -1 } else { 1 };
            }
            i = l_end;
            j = r_end;
            continue;
        }
        let diff = i32::from(lb.to_ascii_lowercase()) - i32::from(rb.to_ascii_lowercase());
        if diff != 0 {
            return diff;
        }
        i += 1;
        j += 1;
    }
    left.len().cmp(&right.len()) as i32
}

// 2. Cow-based kotlin_lowercase + zero-alloc decimal parse + batch title helper in util/chapter.rs:
fn kotlin_lowercase(s: &str) -> std::borrow::Cow<'_, str> {
    if s.is_ascii() {
        if !s.bytes().any(|b| b.is_ascii_uppercase()) {
            return std::borrow::Cow::Borrowed(s);
        }
        return std::borrow::Cow::Owned(s.to_ascii_lowercase());
    }
    if !s.contains('\u{3A3}') {
        return std::borrow::Cow::Owned(s.to_lowercase());
    }
    kotlin_lowercase_with_sigma(s).into()
}

fn check_for_decimal(decimal: Option<&str>, alpha: Option<&str>) -> f64 {
    if let Some(value) = decimal {
        return value.parse::<f64>().unwrap_or(0.0);
    }
    // ... alpha handling unchanged ...
}
```
Also add `pub fn parse_chapter_number_with_lower_title(lower_title: &str, chapter_name: &str, chapter_number: f64) -> f64` and call it from `chapter/ops.rs` loops so `manga_title` is lowercased once per manga instead of once per chapter.

#### Benchmark & Verification Harness
```rust
// Verify bit-for-bit parity against the existing 400+ JVM-generated fixtures:
// cargo test --manifest-path rust/core/Cargo.toml util::generated_tests
// Criterion micro-benchmark (sorting 10,000 chapter names + parsing 50,000 chapters):
// Expected: natural sort 10-30x faster (0 allocs); ChapterRecognition 5-10x faster.
```

---

## Tier 2 — High-Leverage Multiplier Wins (Next ~30% of Work → ~15% of Gains)

### #11. Turso Connection Pool, Tuning PRAGMAs (`busy_timeout`, `synchronous`, `cache_size`), Prepared Stmt Cache & `simd` Feature
- **Category:** Database / Concurrency | **Impact:** High | **Effort:** Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/db/mod.rs:5-25`
  - `rust/core/Cargo.toml:37`
  - 52 `db::connect(&self.db)` call sites across 21 production files (`graphql/loaders/*`, `rest/about.rs:40`, `rest/tracker.rs:37`, `rest/webview.rs:28`, `opds/controller.rs:56`, `opds/builder/mod.rs:111`)

#### Kotlin/Java Carryover Diagnosis
1. **Connection churn + `PRAGMA` per query:** Every DataLoader batch, REST handler, and OPDS handler calls `db::connect(&db)`, creating a new `turso::Connection` and running `PRAGMA foreign_keys = ON`. Even stateless routes (`rest/about.rs`, `rest/tracker.rs`, `rest/webview.rs`) open a DB connection they never query!
2. **Missing `PRAGMA busy_timeout`:** `rust/research/turso.md` confirms Turso WAL supports `busy_timeout` and returns `SQLITE_BUSY` immediately to concurrent writers (downloads + updater + GraphQL mutations) when unset.
3. **Missing tuning PRAGMAs & `simd` feature:** `core/Cargo.toml:37` disables all Turso features (`default-features = false`) — omitting even the pure-Rust `simd` feature recommended by `rust/research/turso.md:52,136` (keeping `mimalloc` and `tls-aws-lc` OFF as required by `AGENTS.md`).

#### Before
```rust
// rust/core/src/db/mod.rs:5-9
pub async fn connect(db: &Database) -> turso::Result<Connection> {
    let conn = db.connect()?;
    conn.execute("PRAGMA foreign_keys = ON", ()).await?;
    Ok(conn)
}
```
```toml
# rust/core/Cargo.toml:37
turso = { version = "=0.9.0-pre.8", default-features = false }
```

#### After
```toml
# rust/core/Cargo.toml (pure-Rust SIMD without C mimalloc or aws-lc-rs; verify clean build):
turso = { version = "=0.9.0-pre.8", default-features = false, features = ["simd"] }
```
```rust
// Pooled pre-configured Turso connections in rust/core/src/db/mod.rs:
pub async fn connect(db: &Database) -> turso::Result<Connection> {
    let conn = db.connect()?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;
         PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -32000;
         PRAGMA temp_store = MEMORY;",
    )
    .await?;
    Ok(conn)
}

pub struct DbPool {
    db: Arc<Database>,
    idle: tokio::sync::Mutex<Vec<Connection>>,
    max_idle: usize,
}

impl DbPool {
    pub async fn checkout(&self) -> turso::Result<PooledConnection<'_>> {
        let existing = self.idle.lock().await.pop();
        let conn = match existing {
            Some(conn) => conn,
            None => connect(&self.db).await?,
        };
        Ok(PooledConnection { pool: self, conn: Some(conn) })
    }
}
```
Pass a single checked-out connection per HTTP/OPDS/GraphQL request (or check out from `DbPool` in DataLoaders), and remove unused `db::connect` calls in `rest/about.rs`, `rest/tracker.rs`, and `rest/webview.rs`.

#### Benchmark & Verification Harness
Run concurrent writer stress test (4 tasks executing `updateChapters` + 4 tasks reading `mangas` for 5 s) verifying 0 `SQLITE_BUSY` errors and measuring p99 query latency; verify all `PRAGMA`s succeed on `turso 0.9.0-pre.8` in `db/tests.rs`.

---

### #12. `LocalSource`: Fix O(M²) Directory Walks, `stat()` Inside Sort Comparator & Double Archive Opens
- **Category:** Algorithm / I/O / Concurrency | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/local/file_system.rs:38-63`
  - `rust/core/src/local/source.rs:120-186, 276-290, 524-544`
  - `rust/core/src/local/loader.rs:11-16, 41-43`, `rust/core/src/local/catalogue.rs:17-91`, `rust/core/src/local/cover.rs:47-57`

#### Kotlin/Java Carryover Diagnosis
1. **75 million syscalls for 5,000 local manga:** `files_in_manga_directory(name)` scans the **entire `base_directories`** via `fs::read_dir(base)` to locate a single folder `name` instead of probing `base.join(name)`. `get_search_manga` then calls `search_dirs(...)` **twice** and calls `to_manga` twice + `load_manga_metadata` once for every manga — throwing away the mutated `manga` from the first loop!
2. **$O(N \log N)$ `stat()` syscalls inside `sort_by_modified` (`local/source.rs:534-544`):** Calls `std::fs::metadata(a)` inside the sort comparator (~130,000 `stat` calls for 5,000 dirs) instead of `sort_by_cached_key` (5,000 calls).
3. **Double archive open in `cover_bytes`, blocking FS on Tokio threads in `local/catalogue.rs`, heap `Vec` for 12-byte `read_head`, and double create+write in `LocalCovers::update`.**

#### Before
```rust
// rust/core/src/local/file_system.rs:45-54
pub fn files_in_manga_directory(&self, name: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for base in &self.base_directories {
        if let Ok(entries) = std::fs::read_dir(base) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && file_name(&path) == name && let Ok(children) = std::fs::read_dir(&path) { ... }
// rust/core/src/local/source.rs:132-140, 534-540
for dir in self.search_dirs(query, filters, last_modified_limit) {
    let mut manga = self.to_manga(&dir)?;
    self.load_manga_metadata(&mut manga)?;
}
let mangas: Vec<Manga> = self.search_dirs(query, filters, last_modified_limit)
    .iter().map(|dir| self.to_manga(dir)).collect::<Result<_, _>>()?;
...
fn sort_by_modified(paths: &mut [PathBuf], ascending: bool) {
    paths.sort_by(|a, b| {
        let ordering = last_modified_millis(a).cmp(&last_modified_millis(b)); ...
    });
}
```

#### After
```rust
// 1. O(1) direct path lookup (with path-traversal guard):
pub fn files_in_manga_directory(&self, name: &str) -> Vec<PathBuf> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Vec::new();
    }
    let mut files = Vec::new();
    for base in &self.base_directories {
        let path = base.join(name);
        if path.is_dir() && let Ok(children) = std::fs::read_dir(&path) {
            files.extend(children.flatten().map(|e| e.path()));
        }
    }
    files
}

// 2. Single-pass get_search_manga (keep mutated Manga, eliminate 2nd search_dirs):
let mut mangas = Vec::new();
for dir in self.search_dirs(query, filters, last_modified_limit) {
    let mut manga = self.to_manga(&dir)?;
    self.load_manga_metadata(&mut manga)?;
    mangas.push(manga);
}

// 3. O(N) cached metadata sort & stack [u8; 12] in read_head:
fn sort_by_modified(paths: &mut [PathBuf], ascending: bool) {
    paths.sort_by_cached_key(|path| {
        let ts = last_modified_millis(path);
        if ascending { ts } else { i64::MAX - ts }
    });
}
```
Also wrap `LocalSource`'s `impl Source` async methods (`catalogue.rs:17-91`) in `tokio::task::spawn_blocking`, read cover index 0 from the same open `ZipArchive`/`EpubFile` in `cover_bytes`, and remove the redundant `File::create` in `local/cover.rs:50`.

#### Benchmark & Verification Harness
Create 500 synthetic local manga folders in a temp dir and time `LocalSource::get_search_manga` before & after (expected: >50× speedup). Verify with `cargo test --manifest-path rust/core/Cargo.toml local`.

---

### #13. `WasmHost`: Safe On-Disk Compilation Cache, Shared Host Across Installs, Parallel Engine Compile, Pooling & Epoch Limits
- **Category:** WASM / Startup / Reliability | **Impact:** High | **Effort:** Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/source/wasm.rs:71-112, 146-156, 190-224, 307-374, 436-441`
  - `rust/core/src/source/wasm_extensions.rs:55-123`
  - `rust/core/src/graphql/api_source/extension_mutation.rs:160`
  - `rust/source-api/src/call.rs:76-115`, `rust/source-api/src/guest.rs:136-141`

#### Kotlin/Java Carryover Diagnosis
1. **Recompiles every `.wasm` with Cranelift on every server boot:** `Config::new()` enables zero disk caching. Note that unlike `Component::deserialize` (unsafe), Wasmtime 51's `wasmtime::Cache` (`CacheConfig`) is **100% safe Rust**!
2. **Leaks a brand-new `WasmHost` + `Engine` + `HostHttp` (`reqwest::Client`) on every runtime extension install (`wasm_extensions.rs:55-66`):** Installing 10 descriptor `.json` sites sharing `engines/<sha256>.wasm` compiles the same engine 10 separate times and isolates their Cloudflare cookie jars!
3. **Sequential single-core startup (`wasm_extensions.rs:68-87`) + unbatched auto-commit SQL in `persist_wasm_extensions` (50–300 fsyncs).**
4. **No `PoolingAllocationConfig`, `StoreLimits`, or `epoch_interruption`:** One hung/OOM extension can permanently wedge one of the 8 semaphore permits.
5. **Double JSON DOM inside WASM guest (`source-api/src/call.rs:76-83`) + host deep-clones (`wasm.rs:341-363`) + unbounded `PreferenceState::updates` `Vec`:** Guest builds a `serde_json::Value` DOM for 1,000+ chapters just to `.to_string()` it; host clones `SManga`/`&[SChapter]` just to serialize `&Call`.

#### Before
```rust
// rust/core/src/source/wasm.rs:190-201
pub fn new(http: Arc<dyn Http>) -> Result<Self, SourceError> {
    let engine = Engine::new(&Config::new()).map_err(other)?;
    ...
}
// rust/core/src/source/wasm_extensions.rs:55-66
pub async fn load_files(registry: &SourceRegistry, paths: Vec<PathBuf>) -> Result<Loaded, SourceError> {
    let host = WasmHost::new(Arc::new(HostHttp::with_config(USER_AGENT, registry.config().cloned())?))?;
    for path in paths { ... host.load(&engine, &descriptor).await ... }
}
// rust/source-api/src/call.rs:76-78 & guest.rs:140
fn to_value(value: impl Serialize) -> Result<Value, SourceError> { serde_json::to_value(value)... }
Ok(value.to_string())
```

#### After
```rust
// 1. Safe Wasmtime disk cache + epoch interruption + pooling allocator + StoreLimits:
pub fn new(http: Arc<dyn Http>, cache_dir: Option<&Path>) -> Result<Self, SourceError> {
    let mut config = Config::new();
    config.async_support(true).epoch_interruption(true);
    if let Some(dir) = cache_dir {
        let mut cache_cfg = wasmtime::CacheConfig::new();
        cache_cfg.with_directory(dir);
        if let Ok(cache) = wasmtime::Cache::new(cache_cfg) {
            config.cache(Some(cache));
        }
    }
    let mut pool = wasmtime::PoolingAllocationConfig::default();
    pool.total_component_instances(64).total_memories(64);
    config.allocation_strategy(wasmtime::InstanceAllocationStrategy::Pooling(pool));
    let engine = Engine::new(&config).map_err(other)?;
    // Spawn lightweight 100ms epoch ticker task; set store.set_epoch_deadline(300) + StoreLimitsBuilder (e.g. 128 MB) per call.
    ...
}

// 2. Reuse one OnceLock<Arc<WasmHost>> on SourceRegistry; compile distinct .wasm engines in parallel via JoinSet + spawn_blocking.
// 3. Deduplicate PreferenceState::updates with IndexMap<(i64, usize), PrefValue>.
// 4. Direct serde_json::to_string in source-api/src/call.rs (skip Value DOM) + borrowed CallRef<'a> on host:
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum CallRef<'a> {
    PrepareChapters { manga: &'a SManga, chapters: &'a [SChapter] },
    Urls { manga: Option<&'a SManga>, chapters: &'a [SChapter] },
    PageList { chapter: &'a SChapter },
    ImageUrl { page: &'a Page },
}
```
Also wrap `persist_wasm_extensions` (`wasm_extensions.rs:89-123`) in `BEGIN ... COMMIT` with prepared `INSERT` statements.

#### Benchmark & Verification Harness
Time cold & warm boot with 20 `.wasm` extensions in a scratch `rootDir` (expected: cold 4–8× faster via parallel compile, warm 5–20× faster via Wasmtime disk cache). Run `cargo test --lib installs_and_uninstalls_a_signed_wasm_extension -- --ignored` and `core/tests/wasm_live.rs`.

---

### #14. `HostHttp`: Guard Empty UA Map, Zero-Copy `Vec::from(Bytes)`, Request Timeouts & `DashMap`
- **Category:** HTTP / Memory / Reliability | **Impact:** High | **Effort:** Low | **Status:** Drop-in
- **Locations:** `rust/core/src/source/host_http.rs:211-235, 256-293`

#### Kotlin/Java Carryover Diagnosis
Every outbound extension HTTP call (fetching every manga page, cover, and chapter list):
1. Parses the full URL with `url::Url::parse`, heap-allocates `host: String`, and acquires `user_agents.read()` **even when `user_agents` is completely empty** (no Cloudflare solve has occurred).
2. Calls `response.bytes().await?.to_vec()` — performing a full **2–10 MB `memcpy`** out of `bytes::Bytes` instead of `Vec::from(bytes)` (O(1) buffer reuse when uniquely owned).
3. Clones `request.body` upfront even when FlareSolverr is disabled or not triggered.
4. Configures **zero `connect_timeout` or `read_timeout`** on `reqwest::Client`, allowing a stalled origin server to permanently hold a WASM instance + semaphore permit.

#### Before
```rust
// rust/core/src/source/host_http.rs:228-234, 256-260, 286-291
let client = reqwest::Client::builder()
    .user_agent(user_agent)
    .cookie_provider(Arc::clone(&cookie_jar))
    .build()...?;
...
let host_ua = override_user_agent.map(str::to_owned).or_else(|| {
    let host = url_host(&request.url)?;
    self.user_agents.read().ok()?.get(&host).cloned()
});
...
let body = response.bytes().await.map_err(|_| SourceError::Io { host_unreachable: false })?.to_vec();
```

#### After
```rust
// 1. Add sensible network timeouts on Client:
let client = reqwest::Client::builder()
    .user_agent(user_agent)
    .cookie_provider(Arc::clone(&cookie_jar))
    .connect_timeout(Duration::from_secs(15))
    .read_timeout(Duration::from_secs(60))
    .pool_idle_timeout(Duration::from_secs(90))
    .build()
    .map_err(|error| SourceError::Other(error.to_string()))?;

// 2. AtomicBool fast path skips URL parse + RwLock when no Cloudflare UA overrides exist:
let host_ua = override_user_agent.map(str::to_owned).or_else(|| {
    if !self.has_user_agents.load(Ordering::Relaxed) {
        return None;
    }
    let parsed = url::Url::parse(&request.url).ok()?;
    let host = parsed.host_str()?;
    self.user_agents.read().ok()?.get(host).cloned()
});

// 3. O(1) zero-copy conversion when Bytes is uniquely owned:
let body = Vec::from(
    response
        .bytes()
        .await
        .map_err(|_| SourceError::Io { host_unreachable: false })?,
);
```

#### Benchmark & Verification Harness
Run `cargo test --manifest-path rust/core/Cargo.toml host_http` (7 mock-site + FlareSolverr tests) and benchmark 100 × 4 MB local-HTTP downloads comparing `.to_vec()` vs `Vec::from(bytes)`.

---

### #15. SQL Anti-Patterns: `category_manga` Triple Scan, `get_recent_chapters` Full-Table Load, & `IN (SELECT)` → `EXISTS`
- **Category:** Database / Memory | **Impact:** High | **Effort:** Low | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/library/category_manga.rs:18-24, 158-177, 261-268`
  - `rust/core/src/manga/manga_ops.rs:226-247`
  - `rust/core/src/chapter/ops.rs:1138-1168`
  - `rust/core/src/opds/repository/manga.rs:251-257`, `rust/core/src/opds/repository/mod.rs:255-264`
  - `rust/core/src/user/code.rs:385-394`

#### Kotlin/Java Carryover Diagnosis
1. **Triple chapter scan (`category_manga.rs:18-24`):** `get_category_manga_list` ALREADY `LEFT JOIN`s `chapter c` and `chapteruser cu` with `GROUP BY m.id`, yet executes **2 additional correlated subqueries** over `chapter`+`chapteruser` per manga (150k joins instead of 50k). `manga_ops.rs:226-247` similarly runs 3 separate `SELECT count(*)` queries.
2. **Full-table materialization + in-memory pagination (`chapter/ops.rs:1138-1168`):** `get_recent_chapters` loads ALL 50,000+ recent chapters (including full manga `description`, `genre`, and JSON-parsed `memo`) into a Rust `Vec`, only to slice 20 items!
3. **Materialized `IN (SELECT ...)` in OPDS (`opds/repository/manga.rs:251-257`):** Scans all 50k+ chapters twice per library feed instead of short-circuiting with correlated `EXISTS`.
4. **Full-table scan in Rust (`user/code.rs:385-394`):** `username_exists` selects every `username` row to compare `.to_lowercase()` in Rust instead of SQL `WHERE LOWER(username) = LOWER(?1) LIMIT 1`.

#### Before
```rust
// rust/core/src/library/category_manga.rs:18-24
const AGGREGATES: &str = "(SELECT count(*) FROM chapter c2 LEFT JOIN chapteruser cu2 \
    ON c2.id = cu2.chapter AND cu2.user_id = ? \
    WHERE (cu2.read = 0 OR cu2.read IS NULL) AND c2.manga = m.id) AS unread_count, \
    (SELECT count(*) FROM chapter c3 LEFT JOIN chapteruser cu3 \
    ON c3.id = cu3.chapter AND cu3.user_id = ? \
    WHERE cu3.is_downloaded = 1 AND c3.manga = m.id) AS download_count, \
    count(c.id) AS chapter_count, max(cu.last_read_at) AS last_read_at";

// rust/core/src/chapter/ops.rs:1158-1167
while let Some(row) = rows.next().await? {
    items.push(MangaChapter { manga: recent_manga_from_row(&row, 13)?, chapter: chapter_from_row(&row, 0)? });
}
Ok(paginated_from(page_num, PAGINATION_FACTOR, items))
```

#### After
```rust
// 1. Single-pass conditional aggregates in library/category_manga.rs (eliminates 2 correlated subqueries):
const AGGREGATES: &str = "COALESCE(SUM(CASE WHEN c.id IS NOT NULL AND (cu.read = 0 OR cu.read IS NULL) THEN 1 ELSE 0 END), 0) AS unread_count, \
    COALESCE(SUM(CASE WHEN c.id IS NOT NULL AND cu.is_downloaded = 1 THEN 1 ELSE 0 END), 0) AS download_count, \
    COUNT(c.id) AS chapter_count, MAX(cu.last_read_at) AS last_read_at";

// 2. Single-query counts in manga/manga_ops.rs:226-247:
// SELECT COUNT(c.id),
//        COALESCE(SUM(CASE WHEN cu.read = 0 OR cu.read IS NULL THEN 1 ELSE 0 END), 0),
//        COALESCE(SUM(CASE WHEN cu.is_downloaded = 1 THEN 1 ELSE 0 END), 0)
// FROM chapter c LEFT JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = ?1
// WHERE c.manga = ?2

// 3. SQL LIMIT/OFFSET in chapter/ops.rs::get_recent_chapters (fetches 21 rows instead of 50,000!):
let limit = i64::try_from(PAGINATION_FACTOR + 1).unwrap_or(21);
let offset = i64::from(page_num) * i64::try_from(PAGINATION_FACTOR).unwrap_or(20);
// ... ORDER BY c.fetched_at DESC LIMIT ?2 OFFSET ?3
let has_next_page = items.len() > PAGINATION_FACTOR;
items.truncate(PAGINATION_FACTOR);
```
And in `opds/repository/manga.rs:251-257`, replace `m.id IN (SELECT c2.manga FROM chapter c2 ...)` with `EXISTS (SELECT 1 FROM chapter c2 LEFT JOIN chapteruser cu2 ON cu2.chapter = c2.id AND cu2.user_id = ? WHERE c2.manga = m.id AND ...)`.

#### Benchmark & Verification Harness
Seed 1,000 manga × 50 chapters in `temp_db()`, time `get_recent_chapters(page_num = 0)` and `get_category_manga_list` (expected: `get_recent_chapters` 100×+ faster and 100× less RAM; `category_manga` ~3× faster). Verify via `cargo test --manifest-path rust/core/Cargo.toml library chapter opds`.

---

### #16. Batch Autocommitted Write Loops (`updateChapters`, `updateMangas`, `track_ops`, `user_settings`, `chapter/ops`)
- **Category:** Database | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/graphql/api_manga/chapter_mutation.rs:251-287` (`apply_chapter_patch`)
  - `rust/core/src/graphql/api_manga/manga_mutation.rs:219-235` (`apply_manga_patch`)
  - `rust/core/src/graphql/api_track/track_ops.rs:145-193` (`insert_track_searches`)
  - `rust/core/src/graphql/api_user/user_mutation.rs:435-461`, `rust/core/src/graphql/api_category/category_mutation.rs:559-580, 616-655, 791-829`
  - `rust/core/src/user/settings.rs:773-796`, `rust/core/src/user/meta.rs:21-28`
  - `rust/core/src/chapter/ops.rs:758-761, 887-898`, `rust/core/src/chapter/download_ready.rs:28-55`, `rust/core/src/library/category.rs:363-371`

#### Kotlin/Java Carryover Diagnosis
Kotlin Exposed auto-wraps `transaction { ... }` blocks, whereas the Rust port translated many multi-row mutation loops into bare `conn.execute(...)` loops in autocommit mode:
- Marking 500 chapters read (`updateChapters`) runs **500 separate fsynced autocommit transactions** + 500 dynamic SQL string builds!
- `reset_moved_user_settings` runs 31 separate `DELETE`s instead of 1 `DELETE FROM usersettings WHERE user_id = ?1`.
- `clamp_last_page_reads` (`chapter/download_ready.rs:28-55`) runs `SELECT` + $U$ individual `UPDATE`s instead of 1 set-based `UPDATE`.
- `insert_track_searches` runs $N$ autocommitted `INSERT`s + $N$ follow-up `SELECT`s instead of 1 transaction with `RETURNING id` (supported in Turso per `turso.md` N10).
- `normalize_categories_raw` runs `UPDATE category SET sort_order = ?` even when `current_order == order`.

#### Before
```rust
// rust/core/src/graphql/api_manga/chapter_mutation.rs:251-287
for &chapter_id in ids {
    let sql = format!("INSERT INTO chapteruser ({}) VALUES ({placeholders}) ON CONFLICT (user_id, chapter) DO UPDATE SET {}", ...);
    conn.execute(&sql, params).await?;
}
// rust/core/src/chapter/download_ready.rs:28-55
let mut rows = conn.query("SELECT id, last_page_read FROM chapteruser WHERE chapter = ?", ...).await?;
while let Some(row) = rows.next().await? {
    if last_page >= page_count {
        conn.execute("UPDATE chapteruser SET last_page_read = ? WHERE id = ?", ...).await?;
    }
}
```

#### After
```rust
// 1. Single transaction + single prepared statement (or chunked multi-row VALUES) in apply_chapter_patch:
conn.execute_batch("BEGIN IMMEDIATE").await?;
let result: Result<(), Error> = async {
    let sql = build_chapter_patch_upsert_sql(&patch);
    let mut stmt = conn.prepare(&sql).await?;
    for &chapter_id in ids {
        stmt.execute(build_params(user_id, chapter_id, &patch)).await?;
    }
    Ok(())
}.await;
finish_tx(conn, result).await?;

// 2. Single set-based SQL in clamp_last_page_reads:
conn.execute(
    "UPDATE chapteruser SET last_page_read = MAX(0, ?1 - 1) WHERE chapter = ?2 AND last_page_read >= ?1",
    (page_count, chapter_id),
).await?;

// 3. Single DELETE in reset_moved_user_settings:
conn.execute("DELETE FROM usersettings WHERE user_id = ?1", (user_id,)).await?;

// 4. Single set-based INSERT..SELECT in mark_prev_read (chapter/ops.rs:758):
// INSERT INTO chapteruser (chapter, user_id, read, last_read_at)
// SELECT id, ?1, 1, ?2 FROM chapter WHERE manga = ?3 AND source_order < ?4
// ON CONFLICT (chapter, user_id) DO UPDATE SET read = 1, last_read_at = excluded.last_read_at
```

#### Benchmark & Verification Harness
Benchmark `updateChapters` on 500 chapter IDs in `temp_db()` (expected: ~1,500 ms → <15 ms, ~100× speedup). Verify with `cargo test --manifest-path rust/core/Cargo.toml graphql chapter user library`.

---

### #17. Eliminate Remaining N+1 Queries (Settings 31→1, Source Browse, OPDS Chapters, Zero-DB Track `display_score`)
- **Category:** Database | **Impact:** High | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/graphql/api_user/settings_types.rs:2213-2299` (31 sequential queries per `settings` load!)
  - `rust/core/src/manga/manga_list.rs:91-125` (20–50 sequential queries per source browse page)
  - `rust/core/src/opds/builder/mod.rs:89-100`, `rust/core/src/opds/repository/{manga.rs:62,212, chapter.rs:59-70,132,140,154-157,229, navigation.rs:91,119}`
  - `rust/core/src/graphql/loaders/track_data_loader.rs:331-420`, `rust/core/src/graphql/types/track_type.rs:143-150, 232-239`
  - `rust/core/src/chapter/ops.rs:230-239, 559-581, 1177-1192`, `rust/core/src/manga/manga_ops.rs:81-98`

#### Kotlin/Java Carryover Diagnosis
1. **31 sequential SQL queries for `load_user_settings` (`settings_types.rs:2213-2299`):** Reads each of the 31 user settings via individual `SELECT value FROM usersettings WHERE user_id = ?1 AND key = ?2`. OPDS `load_settings` (`opds/builder/mod.rs:89-100`) repeats the same N+1 pattern (6–8 queries per OPDS request) AND repositories re-query `opdsItemsPerPage` again!
2. **Source browse N+1 (`manga/manga_list.rs:91-125`):** Queries `WHERE m.source = ?1 AND m.url = ?2` once per manga returned by an extension (20–50 queries per browse page).
3. **OPDS chapters N+1 path lookup (`opds/repository/chapter.rs:59-70`):** Calls `download.layout.resolve(conn, entry.manga_id, entry.id)` for every chapter of the same manga.
4. **Completely redundant DB re-fetch for `display_score` (`track_type.rs:143-150, 232-239`):** `TrackRecordType` and `TrackSearchType` ALREADY hold `tracker_id` and `score` in memory, yet delegate to `DisplayScoreForTrackRecordDataLoader` which opens a new DB connection and re-SELECTs 14–18 columns just to format `score`!
5. **Over-fetching 13 columns + JSON `memo` for 1 field (`chapter/ops.rs:230, 559, 1177`):** `update_chapter_list_database` runs 3 queries where `chapters_in_db` already has the data; `update_chapter_progress` queries `chapter` twice.

#### Before
```rust
// rust/core/src/graphql/api_user/settings_types.rs:2213-2220
pub async fn load_user_settings(conn: &Connection, user_id: i32) -> UserSettingsType {
    let uid = i64::from(user_id);
    UserSettingsType {
        exclude_unread_chapters: val_bool(&user_val(conn, uid, "excludeUnreadChapters").await, true),
        exclude_not_started: val_bool(&user_val(conn, uid, "excludeNotStarted").await, true),
        // ... 29 more sequential DB queries ...
    }
}
// rust/core/src/graphql/types/track_type.rs:143-150
async fn display_score(&self, ctx: &Context<'_>) -> Result<String> {
    let loader = ctx.data::<DataLoader<DisplayScoreForTrackRecordDataLoader>>()?;
    Ok(loader.load_one(self.id).await.map_err(loader_error)?.unwrap_or_default())
}
```

#### After
```rust
// 1. Single-query load_all_user_settings in rust/core/src/user/settings.rs:
pub async fn load_all_raw(conn: &Connection, user_id: i64) -> Result<HashMap<String, String>> {
    let mut rows = conn
        .query("SELECT key, value FROM usersettings WHERE user_id = ?1", (user_id,))
        .await?;
    let mut map = HashMap::with_capacity(32);
    while let Some(row) = rows.next().await? {
        map.insert(row.get::<String>(0)?, row.get::<String>(1)?);
    }
    Ok(map)
}
// Both GraphQL load_user_settings and OPDS load_settings read from this 1-query HashMap!

// 2. Zero-DB display_score directly from self in graphql/types/track_type.rs:
async fn display_score(&self, ctx: &Context<'_>) -> Result<String> {
    let gql = ctx.data::<GraphQLContext>()?;
    let user_id = ctx.data::<AuthenticatedUser>()?.id;
    Ok(gql.trackers
        .get_tracker(self.tracker_id)
        .map_or_else(String::new, |t| t.display_score(user_id, self.score)))
}

// 3. Batch source browse lookup in manga/manga_list.rs (chunked IN (..500..)):
// SELECT ... FROM manga m WHERE m.source = ?1 AND m.url IN (?2, ?3, ...)
```

#### Benchmark & Verification Harness
Count queries for `query { settings { excludeUnreadChapters ... } }` (31 → 1) and `trackRecords { nodes { displayScore } }` (N+1 → 0). Run `cargo test --manifest-path rust/core/Cargo.toml graphql opds manga`.

---

### #18. `chapter::ops` O(N²) Diff/Update, Skip Unchanged Chapter `UPDATE`s, Chunked `IN (...)`, & `category_manga` `HashSet`
- **Category:** Algorithm / Database | **Impact:** High | **Effort:** Low | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/chapter/ops.rs:163-167, 271, 309, 450-484, 513-514, 784, 925, 1078`
  - `rust/core/src/library/category_manga.rs:88-104`, `rust/core/src/library/category.rs:87-132`

#### Kotlin/Java Carryover Diagnosis
1. **2,000,000 linear comparisons + 1,000 unnecessary `UPDATE`s per 1,000-chapter manga refresh (`chapter/ops.rs:450-481, 513-514`):** `partition_chapter_changes` runs `chapters_in_db.iter().find(|ch| ch.url == fetched.url)` inside the fetched loop ($O(C^2)$), and `update_existing_chapters` runs `chapters_in_db.iter().find(|db_ch| db_ch.id == chapter.id)` ($O(C^2)$) AND executes `UPDATE chapter SET ...` (touching 5 B-tree indexes + re-serializing `memo` JSON) even when **zero columns changed**!
2. **$O(N^2)$ `Vec::contains` in `select_new_chapter_ids_to_download`, `add_mangas_to_categories` (plus redundant pre-`SELECT` before `ON CONFLICT DO NOTHING`), and `create_categories_inner`.**
3. **Unchunked `IN (?, ?, ...)` lists:** Bulk operations >999 IDs risk hitting `SQLITE_MAX_VARIABLE_NUMBER`.

#### Before
```rust
// rust/core/src/chapter/ops.rs:450-455, 513-514
for chapter in chapters_to_update {
    let Some(current) = chapters_in_db.iter().find(|db_ch| db_ch.id == chapter.id) else {
        continue;
    };
    // ... unconditionally executes UPDATE chapter SET ... WHERE id = ? ...
}
...
for (index, (fetched, real_url)) in prepared.iter().zip(real_urls).rev().enumerate() {
    let existing = chapters_in_db.iter().find(|ch| ch.url == fetched.url);
```

#### After
```rust
// 1. O(N) HashMap lookup + dirty check before UPDATE in chapter/ops.rs:
let by_url: HashMap<&str, &Chapter> = chapters_in_db
    .iter()
    .map(|ch| (ch.url.as_str(), ch))
    .collect();
// partition_chapter_changes uses `by_url.get(fetched.url.as_str()).copied()` -> O(1)!

let by_id: HashMap<i32, &Chapter> = chapters_in_db
    .iter()
    .map(|ch| (ch.id, ch))
    .collect();
let mut update_stmt = conn.prepare(UPDATE_CHAPTER_SQL).await?;
for chapter in chapters_to_update {
    let Some(current) = by_id.get(&chapter.id).copied() else { continue; };
    if chapter_persisted_fields_eq(current, &chapter) {
        continue;
    }
    update_stmt.execute(chapter_update_params(&chapter)).await?;
}

// 2. Shared chunked IN helper (chunks of 500) + HashSet dedup in category_manga.rs:
// Drop redundant `get_mangas_categories` pre-query in `add_mangas_to_categories` since
// `INSERT INTO categorymanga ... ON CONFLICT (user_id, category, manga) DO NOTHING` is already idempotent.
```

#### Benchmark & Verification Harness
Benchmark `update_chapter_list_database` on a 1,500-chapter manga with 1 newly added chapter (expected: 1,500 `UPDATE`s + 4.5M comparisons → 0 `UPDATE`s + 1 `INSERT` + 1,500 O(1) lookups, >50× faster).

---

### #19. Zero-Copy Archive Size Math (Folder CBZ) & Cached ETag Thumbnail 304 Fast Path
- **Category:** I/O / Memory / CPU | **Impact:** High | **Effort:** Low | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/chapter/download_helper.rs:197-205`
  - `rust/core/src/rest/media.rs:108-109, 153-175`
  - `rust/core/src/graphql/api_manga/manga_mutation.rs:296-304`

#### Kotlin/Java Carryover Diagnosis
1. **Zipping gigabytes in RAM just to read `bytes.len()` (`download_helper.rs:197-205`):** For folder-downloaded chapters, `get_chapter_archive_size` calls `get_archive_bytes_with_size`, which reads EVERY page image on disk and builds an entire ZIP archive in RAM — only to read `.len()` and drop the `Vec<u8>`! When OPDS builds a 100-chapter feed (`opds/repository/chapter.rs:100`), this reads and zips **gigabytes synchronously on the Tokio worker thread**!
2. **Reading & SHA-256 hashing full cover images on every `304 Not Modified` (`rest/media.rs:153-162`):** Every WebUI reload with 200 cached thumbnails reads all 200 full cover files from disk and runs `Sha256::digest` on Tokio workers just to return `304`! Plus line 109 writes resized thumbnails non-atomically (race condition on concurrent first load), and `manga_mutation.rs:296-304` spawns unbounded `tokio::spawn` tasks per manga on bulk updates.

#### Before
```rust
// rust/core/src/chapter/download_helper.rs:197-205
pub fn get_chapter_archive_size(paths: &ChapterPaths, download_as_cbz: bool) -> Result<u64> {
    match ChapterFiles::select(paths, download_as_cbz) {
        ChapterFiles::Archive(cbz) => Ok(fs::metadata(&cbz)?.len()),
        ChapterFiles::Folder(_) => {
            let (_, size) = get_archive_bytes_with_size(paths, download_as_cbz)?;
            Ok(size)
        }
    }
}
// rust/core/src/rest/media.rs:153-162
let (bytes, mime) = manga_thumbnail(&conn, &thumbnails, manga_id).await?;
let browser_thumb = accepts_browser_thumb(&headers, &query);
let hash = short_hash(&bytes);
let etag = if browser_thumb { format!("W/\"{hash}-t400\"") } else { format!("W/\"{hash}\"") };
if if_none_match_matches(&headers, &etag) { ... }
```

#### After
```rust
// 1. Exact O(pages) stat-only Stored ZIP size (0 image bytes read, 0 MB allocated):
pub fn stored_zip_size_for_folder(dir: &Path) -> Result<u64> {
    const LOCAL_HEADER_FIXED: u64 = 30;
    const CENTRAL_HEADER_FIXED: u64 = 46;
    const EOCD_FIXED: u64 = 22;
    let mut total = EOCD_FIXED;
    for entry in sorted_folder_entries(dir)? {
        let name_len = u64::try_from(entry.name.len()).unwrap_or(0);
        let file_len = fs::metadata(&entry.path)?.len();
        // Verify ZipWriter's exact extra-field len (e.g. extended timestamp if enabled) with a unit test!
        total += LOCAL_HEADER_FIXED + name_len + file_len + CENTRAL_HEADER_FIXED + name_len;
    }
    Ok(total)
}

// 2. Metadata-keyed ETag hash cache in rest/media.rs (exact same ETag bytes, 0 file read on 304!):
// Cache `HashMap<i64, (PathBuf, u64, SystemTime, String)>` (manga_id -> (path, len, mtime, short_hash)).
// On request with If-None-Match: stat thumbnail path; if (path, len, mtime) matches cached entry and
// `if_none_match_matches(&headers, &etag)`, return 304 IMMEDIATELY without reading or hashing bytes!
// Write resized JPEGs via `<path>.<pid>.tmp` + `tokio::fs::rename`.
// Bound `manga_mutation.rs:296` spawns with a static `Semaphore::new(6)`.
```

#### Benchmark & Verification Harness
Write a unit test asserting `stored_zip_size_for_folder(&dir) == get_archive_bytes_with_size(&paths, false)?.1` byte-for-byte on 1, 10, and 50 images, then time 100 folder chapters (expected: seconds + GBs RAM → <5 ms + ~0 KB RAM). Benchmark 200 concurrent thumbnail `If-None-Match` 304 requests.

---

### #20. OPDS Streaming XML Writer (No Cloned DOM) & Pre-Flattened Zero-Alloc i18n Bundles
- **Category:** Memory / CPU | **Impact:** Medium–High | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/opds/xml.rs:38-450`
  - `rust/core/src/opds/i18n.rs:145-183, 201-259, 294-317`

#### Kotlin/Java Carryover Diagnosis
1. **Cloned intermediate DOM + per-node/per-indent heap allocations (`opds/xml.rs`):** Every OPDS feed converts `OpdsFeedXml` into an `Element`/`Attribute` DOM cloning EVERY string, then allocates a new `String` for EVERY attribute escape, EVERY text escape, and TWICE per element for `"  ".repeat(depth)` into an un-preallocated `String::new()`.
2. **9 `Vec` + 9 `String` allocations per translated string (`opds/i18n.rs:161-182, 294-301`):** Every `tr(key, locale)` call allocates 9 candidate locale names (`candidate_names`) to probe 17 static bundles, clones the `&str` to `String`, and `format_message` collects the template into `Vec<char>`!

#### Before
```rust
// rust/core/src/opds/xml.rs:343-362
fn write_element(&mut self, el: &Element, depth: usize) -> Result<(), XmlError> {
    self.out.push_str(&"  ".repeat(depth));
    ...
    self.out.push_str(&escape_text(text)?);
}
// rust/core/src/opds/i18n.rs:161-165, 294-295
let mut push = |parts: &[&str]| {
    let name = parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join("_");
    if !names.contains(&name) { names.push(name); }
};
fn format_message(template: &str, arguments: &[FormatArg<'_>]) -> Result<String, I18nError> {
    let chars: Vec<char> = template.chars().collect();
```

#### After
```rust
// 1. Direct streaming writer into pre-sized String with static indent table & in-place escaping:
const INDENTS: &str = "                                "; // 32 spaces (16 levels)
fn push_indent(out: &mut String, depth: usize) {
    let spaces = depth * 2;
    if spaces <= INDENTS.len() {
        out.push_str(&INDENTS[..spaces]);
    } else {
        for _ in 0..depth { out.push_str("  "); }
    }
}
fn push_escaped_text(out: &mut String, text: &str) {
    let bytes = text.as_bytes();
    let mut last = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let esc = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            _ => continue,
        };
        out.push_str(&text[last..i]);
        out.push_str(esc);
        last = i + 1;
    }
    out.push_str(&text[last..]);
}

// 2. Pre-flatten all 17 i18n bundles with fallback chains once at Localization::initialize(),
//    resolve &HashMap<String, String> ONCE per OPDS request, and parse `%` format specifiers on &str slices!
```

#### Benchmark & Verification Harness
Verify byte-for-byte identical XML output against all existing OPDS jar-generated fixtures (`cargo test --manifest-path rust/core/Cargo.toml opds`), and benchmark serializing a 1,000-entry OPDS feed (expected: 4–8× faster, ~80% fewer allocations).

---

### #21. WebUI Single-Extract Staging + Streaming MD5 + Direct Serve & `unmatched.rs` Single `metadata`
- **Category:** I/O / Concurrency / Memory | **Impact:** Medium–High | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/webui/client.rs:255-309`
  - `rust/core/src/webui/manager.rs:171-186, 269-287, 337-353`
  - `rust/core/src/webui/web_interface.rs:63-72, 129-154`
  - `rust/core/src/server/unmatched.rs:83, 207-258`

#### Kotlin/Java Carryover Diagnosis
1. **Triple I/O on WebUI install:** Downloads ZIP with sync `std::fs::File::write_all` on Tokio worker → extracts hundreds of files to `temporary` → buffers every JS bundle completely into RAM to MD5-hash → deletes `temporary` → extracts the **entire ZIP a second time** into `web_ui_root` → recursively copies every file into `web_ui_serve` even when `subpath` is empty!
2. **`unmatched.rs:83, 213`:** Runs `tokio::fs::metadata(&file)` **twice** per static asset request (discarding the first `Metadata`) and runs `precompress_gzip` synchronously on Tokio workers for up to 8 MB JS bundles.

#### Before
```rust
// rust/core/src/webui/client.rs:269-277
pub async fn is_download_valid(&self, flavor: WebUiFlavor, zip_path: &Path) -> Result<bool, Error> {
    let temporary = std::path::PathBuf::from(zip_path.to_string_lossy().replace(".zip", ""));
    extract_download(zip_path, &temporary)?;
    let valid = self.is_local_web_ui_valid(flavor, &temporary).await?;
    let _ = std::fs::remove_dir_all(&temporary);
    Ok(valid)
}
// rust/core/src/webui/web_interface.rs:67-70
for file in files {
    sum.push_str(&crate::util::lang::md5(&std::fs::read(file)?));
}
```

#### After
```rust
// 1. Streaming MD5 with reusable 16 KB stack buffer (0 multi-MB Vec allocations):
fn md5_file_streaming(path: &Path, buf: &mut [u8; 16 * 1024]) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut ctx = md5::Context::new();
    loop {
        let n = file.read(buf)?;
        if n == 0 { break; }
        ctx.consume(&buf[..n]);
    }
    Ok(format!("{:x}", ctx.compute()))
}
// 2. Extract ONCE into staging dir inside spawn_blocking, validate MD5, then atomic fs::rename(staging, root).
//    When server subpath is empty, serve web_ui_root directly (or hardlink assets + write only index.html).
//    Release Mutex<Prefs> in WebInterface::update_served before disk write.
// 3. Pass Metadata from unmatched.rs::serve into read_response (1 stat instead of 2) and spawn_blocking precompress_gzip.
```

#### Benchmark & Verification Harness
Time full WebUI install + serve cycle in `webui/manager_tests.rs` (expected: ~2–3× faster, ~90% lower peak RAM); verify static serving tests in `server/tests.rs`.

---

### #22. Extension Store Single-Pass JSON + Skip Unchanged Upserts, MAL/KOReader Parallel HTTP, SyncYomi & `h2migrate` Fixes
- **Category:** HTTP / Database / Memory | **Impact:** Medium–High | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/extension/{parse.rs:80-83, fetch.rs:18,31-34,126-131,161-179, list.rs:129-324, install.rs:68-72,159-172, store.rs:31-100}`
  - `rust/core/src/track/myanimelist.rs:349-364, 399-421`, `rust/core/src/track/preferences.rs:160-199`
  - `rust/core/src/koreader/service.rs:47, 182-205`
  - `rust/core/src/syncyomi/merge.rs:35-41, 113, 157-189`
  - `rust/core/src/h2migrate/{mod.rs:98-100, import.rs:135-161, 206-209}`

#### Kotlin/Java Carryover Diagnosis
1. **Extension stores:** `parse.rs:80` parses multi-MB JSON into `serde_json::Value` DOM first, and `fetch.rs:126` tries `decode_legacy_repo` first on EVERY modern store (building and throwing away an entire DOM before parsing again!). `list.rs:274` executes 1,500+ unprepared `UPDATE`s on every refresh even when 0 extensions changed. `install.rs:68` fetches index & `.sig` sequentially and hashes/verifies/writes synchronously on Tokio threads. `store.rs:86` refreshes stores sequentially.
2. **MyAnimeList & KOReader sequential N+1 HTTP:** `myanimelist.rs:349-364` fetches 10 manga details one by one (2–5 s!) and re-reads OAuth JSON 10×; `koreader/service.rs:47` creates a fresh `reqwest::Client::new()` on every `KoreaderSync::new` AND `check_and_pull_progress_batch:195` fetches progress sequentially!
3. **SyncYomi merge:** `syncyomi/merge.rs:35-41, 162` allocates `format!("{source}|{url}")` per manga and clones every key into `IndexSet<String>` instead of a zero-alloc `(i64, &str)` key; lines `177-184` clone the entire `BackupManga` (including all 500–2,000 chapters!) only to overwrite `manga.chapters = chapters` on the very next line!
4. **`h2migrate`:** Runs blocking `Command::new("java").output()` on Tokio worker, unprepared single-row `conn.execute` across 100k+ CSV rows, and double-scans every text cell (`matches(SENTINEL).count()` + `replace`) even when `SENTINEL` is absent.

#### Before
```rust
// rust/core/src/extension/parse.rs:80-83
fn from_json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    Ok(serde_json::from_value(value)?)
}
// rust/core/src/syncyomi/merge.rs:35-41, 177-179
fn manga_key(manga: &BackupManga) -> String {
    format!("{}|{}", manga.source.unwrap_or(0), manga.url.as_deref().unwrap_or(""))
}
let mut manga = (*local_manga).clone(); // clones all 1,000 chapters just to overwrite them!
manga.chapters = chapters;
// rust/core/src/track/myanimelist.rs:353-355
for id in parse_search_ids(&body)? {
    results.push(self.manga_details(user_id, id).await?);
}
```

#### After
```rust
// 1. Direct streaming deserialization in extension/parse.rs:
fn from_json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    Ok(serde_json::from_slice(bytes)?)
}
// In extension/list.rs: diff fields against ExtensionRow before UPDATE, use prepared statements,
// borrow &'a ExtensionInfo in UpdatePlan<'a>, and tokio::try_join! index + .sig fetch in install.rs.

// 2. Zero-alloc (i64, &str) key + chapter-less clone helper in syncyomi/merge.rs:
fn manga_key(manga: &BackupManga) -> (i64, &str) {
    (manga.source.unwrap_or(0), manga.url.as_deref().unwrap_or(""))
}
fn clone_manga_with_chapters(src: &BackupManga, chapters: Vec<BackupChapter>) -> BackupManga {
    BackupManga { chapters, ..clone_manga_without_chapters(src) }
}

// 3. Bounded concurrent detail fetch in track/myanimelist.rs & koreader/service.rs:
// Compute auth_headers ONCE; fan out up to 4 concurrent futures via JoinSet + Semaphore, preserving order.
// Share a single static/injected `reqwest::Client` in KoreaderSync instead of Client::new().

// 4. In h2migrate/import.rs: tokio::process::Command for Java export, prepared multi-row INSERTs (chunks of 100),
//    and fast-path `if !field.contains(SENTINEL) { return Ok(Value::Text(field.to_owned())); }`.
```

#### Benchmark & Verification Harness
Time extension store refresh on a 1,500-entry `index.json`, MAL 10-result search against mock HTTP server (with 50 ms RTT: 500 ms → ~150 ms), and `merge_sync_data` on two 2,000-manga / 50k-chapter backups. Run `cargo test --manifest-path rust/core/Cargo.toml extension track koreader syncyomi h2migrate`.

---

## Tier 3 — Long Tail, Structural Rust Architecture & Developer Velocity (Remaining ~50% → ~5% Runtime / High Ergonomics & Build Speed)

### #23. Split Monolithic `suwayomi-core` (324 Files / 98k LOC) Into Workspace Crates
- **Category:** Build / Compile Time / DX | **Impact:** High (Developer Velocity) | **Effort:** Medium | **Status:** Drop-in
- **Locations:** `rust/core/src/` (`graphql/`: 116 files / 33.9k LOC; `track/`: 18 files / 10.5k LOC; `opds/`: 22 files / 7.1k LOC; `source/`: 9 files / 3.5k LOC + `wasmtime::component::bindgen!`)

#### Kotlin/Java Carryover Diagnosis
ADR-022 built the data core as one crate during cutover to avoid wiring friction. Post-cutover, editing 1 line in `opds`, `track`, or `download` forces `rustc` to re-expand 33.9k lines of `async-graphql-derive` proc-macros (including 3,035-line `settings_types.rs`), `wasmtime::component::bindgen!`, and 2,236-line `html_entities.rs` in one giant codegen unit.

#### Before
```toml
# Single monolithic crate: suwayomi-core (324 files / 98,154 lines)
rust/core/Cargo.toml
```

#### After
```toml
# Inside the unified rust/Cargo.toml workspace (#4), carve out clean leaf crates:
[workspace]
members = [
    "app",
    "core",            # db, config, user, manga, chapter, library, pages, download, update, backup, local, storage
    "source-api",      # WIT + shared source types
    "source-host",     # wasmtime host + HostHttp + extension store (isolates wasmtime bindgen!)
    "track",           # 7 trackers + html_entities.rs (isolates 10.5k LOC!)
    "opds",            # OPDS XML + i18n + feeds (isolates 7.1k LOC!)
    "graphql",         # 116 files / 33.9k LOC of async-graphql macros!
]
```

#### Benchmark & Verification Harness
```powershell
# Measure incremental rebuild time after touching 1 line in opds or download:
Measure-Command { cargo check --manifest-path rust/Cargo.toml -p suwayomi-server }
# Expected: 3-5x faster incremental builds; parallel compilation of leaf crates on clean build.
```

---

### #24. Replace Closed `Arc<dyn>` + `#[async_trait]` Hierarchies (`Tracker`, `Source`, 1-Impl Interfaces) With Enums & Concrete Types
- **Category:** Structural / Memory / Compile Time | **Impact:** Medium | **Effort:** Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/track/{mod.rs:59-172, manager.rs:25-98}` (7 closed trackers, 14 `#[async_trait]` impls, duplicate `services` + `deletable` `Vec<Arc<dyn ...>>`)
  - `rust/core/src/source/registry.rs:19-64` (4 closed server variants: `LocalSource`, `JvmSource`, `WasmSource`, `StubSource`)
  - Single-impl Java interfaces: `WebUiControl` (`webui/manager.rs:408`, `bootstrap.rs:221`), `TimestampStore` (`update/model.rs:158`), `DynTransport` (`koreader_runtime.rs:39`), `KeyValueStore` (2 impls: `MemoryStore`/`FileStore` in `track/preferences.rs:39-130`), `Http` (server always passes `HostHttp` in `source/wasm.rs:33`)

#### Kotlin/Java Carryover Diagnosis
36 `Arc<dyn ...>`, 8 `Box<dyn ...>`, and 31 `#[async_trait]` blocks exist purely because Kotlin modeled everything as `interface`s. Every `#[async_trait]` call heap-allocates a `Pin<Box<dyn Future>>`, forces dynamic vtable dispatch, and compiles `syn 3.0.10` proc-macro expansions — even though Rust edition 2024 supports native `async fn` in traits and all server-side hierarchies are closed sets!

#### Before
```rust
// rust/core/src/track/manager.rs:25-32
pub struct Trackers {
    services: Vec<Arc<dyn Tracker>>,
    deletable: Vec<Arc<dyn DeletableTracker>>,
}
pub fn get_tracker(&self, id: i32) -> Option<Arc<dyn Tracker>> {
    self.services.iter().find(|t| t.id() == id).cloned()
}
```

#### After
```rust
// Zero-vtable, zero-Box<Future> enum dispatch for closed 7-tracker set:
pub enum TrackerService {
    MyAnimeList(MyAnimeList),
    Anilist(Anilist),
    Kitsu(Kitsu),
    MangaUpdates(MangaUpdates),
    Shikimori(Shikimori),
    Bangumi(Bangumi),
    MangaBaka(MangaBaka),
}

impl TrackerService {
    pub fn id(&self) -> i32 {
        match self {
            Self::MyAnimeList(_) => MYANIMELIST,
            Self::Anilist(_) => ANILIST,
            Self::Kitsu(_) => KITSU,
            Self::MangaUpdates(_) => MANGA_UPDATES,
            Self::Shikimori(_) => SHIKIMORI,
            Self::Bangumi(_) => BANGUMI,
            Self::MangaBaka(_) => MANGA_BAKA,
        }
    }

    pub async fn search(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        match self {
            Self::MyAnimeList(t) => t.search(user_id, query).await,
            Self::Anilist(t) => t.search(user_id, query).await,
            // ...
        }
    }
}
// Similarly: replace Arc<dyn WebUiControl> -> Arc<WebInterface>, Arc<dyn TimestampStore> -> MemoryTimestampStore,
// Arc<dyn KeyValueStore> -> enum StoreKind { Memory(..), File(..) }, and Arc<dyn Source> in SourceRegistry ->
// ArcSwap<HashMap<i64, Arc<HostSource>>>!
```

#### Benchmark & Verification Harness
Verify 0 remaining `#[async_trait]` in `rust/core/src` (only kept in `source-api` if guest trait requires dyn-compatibility); measure clean compile time & `rg "Arc<dyn" rust/core/src` count (36 → 0).

---

### #25. Dependency Cleanup: Remove `quick-xml-037`, Drop Global `serde_json` `preserve_order`, & Drop `tower-http` `compression-zstd`
- **Category:** Build / Memory / Binary Size | **Impact:** Medium | **Effort:** Low | **Status:** Drop-in
- **Locations:**
  - `rust/core/Cargo.toml:28-29, 32, 36`
  - `rust/core/src/storage/{mod.rs:15, markup.rs:1-2, metadata/comic_info.rs:1-3}`

#### Kotlin/Java Carryover Diagnosis
1. **Duplicate `quick-xml` (`0.37` AND `0.42`) + dead `serialize` feature:** Only 3 files in `storage/` import `quick_xml_037`, and **0 files use `quick_xml_037::se`/`::de`** (`serialize` is 100% dead weight).
2. **Global `serde_json` `preserve_order` feature (`Cargo.toml:32`):** Switches **every `serde_json::Map` across all 577 crates** (`async-graphql`, `reqwest`, trackers, config) from `BTreeMap` to `IndexMap` (larger struct size + hashing overhead), even though `config/mod.rs` already uses `IndexMap<String, HoconValue>` explicitly!
3. **`tower-http` `compression-zstd` (`Cargo.toml:36`):** Pulls the entire C `zstd-sys` library via `cc` even though browsers/clients happily negotiate `br` and `gzip` (and `unmatched.rs` only pre-compresses gzip).

#### Before
```toml
# rust/core/Cargo.toml:28-36
quick-xml = "0.42.0"
quick-xml-037 = { package = "quick-xml", version = "0.37", features = ["serialize"] }
serde_json = { version = "1", features = ["preserve_order"] }
tower-http = { version = "0.6", features = ["compression-br", "compression-gzip", "compression-zstd"] }
```

#### After
```toml
# rust/core/Cargo.toml:
quick-xml = "0.42.0"
serde_json = "1"
tower-http = { version = "0.6", features = ["compression-br", "compression-gzip"] }
```
Migrate `storage/mod.rs`, `storage/markup.rs`, and `storage/metadata/comic_info.rs` from `quick_xml_037` to `quick_xml` (0.42) — tiny API diff on `Event`/`Reader`/`NsReader`.

#### Benchmark & Verification Harness
Verify `cargo test --manifest-path rust/core/Cargo.toml` (especially config/backup/storage golden fixtures) and `app replay` 554/554, plus confirm `zstd-sys` and `quick-xml 0.37` vanish from `cargo tree`.

---

### #26. Lazy GraphQL `DataLoader`s (43 → On-Demand), `FxHashMap` + `with_capacity`, & Move-by-Value Conversions
- **Category:** Memory / CPU | **Impact:** Medium | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/graphql/loaders/mod.rs:60-287`, `rust/core/src/graphql/context.rs:134-219`
  - `rust/core/src/graphql/types/source_type.rs:147-152, 311-358` (#1 `.clone()` file: 46 clones)
  - `rust/core/src/extension/model.rs:255-280` (#3 `.clone()` file: 32 clones)
  - `rust/core/src/graphql/loaders/*.rs` (14+ `HashMap::new()` without `with_capacity(keys.len())`), `rust/core/src/rest/download.rs:100-103`, `rust/core/src/rest/tracker.rs:40`

#### Kotlin/Java Carryover Diagnosis
1. **43 `DataLoader`s allocated unconditionally on every GraphQL request (`loaders/mod.rs:60-287`):** Even `query { settings { ip } }` allocates 43 `DataLoader` structs + internal `Mutex`/`HashMap`s + duplicate `CategoryByIdLoader` (`context.rs:216`).
2. **Borrow-then-clone on already-owned inputs:** `source_type.rs:148` takes owned `Vec<SourcePreference>` and calls `.iter().map(preference_of)` cloning every string; `extension/model.rs:255` takes `&NetworkExtensionList` right after deserialization and clones all fields of 1,500 extensions!
3. **Un-preallocated maps + SipHash on trusted integer DB IDs:** 94% of `HashMap`s (`140` vs `9`) and 93% of `Vec`s (`394` vs `29`) omit `with_capacity`; `rustc-hash` (`FxHashMap`) is already in `Cargo.lock` and avoids SipHash overhead on `i32`/`i64` DataLoader maps.
4. **Misc small per-request allocs:** `rest/download.rs:100` calls `CHAPTER_COLUMNS.replace(", ", ", c.")` at runtime for a constant SQL string; `rest/tracker.rs:40` copies `&'static [u8]` embedded logos via `.to_vec()`.

#### Before
```rust
// rust/core/src/graphql/types/source_type.rs:147-150
let prefs = source.preferences().await.map_err(|err| Error::new(err.to_string()))?;
Ok(prefs.iter().map(preference_of).collect())
// rust/core/src/rest/download.rs:100-103
let sql = format!("SELECT c.{cols} ... ", cols = CHAPTER_COLUMNS.replace(", ", ", c."));
```

#### After
```rust
// 1. Lazy RequestLoaders with OnceLock<DataLoader<...>> in GraphQL Request data (0 loaders allocated on simple queries).
// 2. Move-by-value conversions:
let prefs = source.preferences().await.map_err(|err| Error::new(err.to_string()))?;
Ok(prefs.into_iter().map(PreferenceType::from).collect())
// Similarly `pub fn into_extension_infos(list: NetworkExtensionList, ...) -> Vec<ExtensionInfo>`.

// 3. Pre-sized FxHashMap in DataLoaders:
let mut out = rustc_hash::FxHashMap::with_capacity_and_hasher(keys.len(), Default::default());

// 4. Static SQL const in rest/download.rs + return &'static [u8] directly in rest/tracker.rs:40.
```

#### Benchmark & Verification Harness
Benchmark `query { aboutServer { name version } }` throughput (43 eager loaders vs 0 lazy loaders) and `into_extension_infos` on a 1,500-entry `NetworkExtensionList`.

---

### #27. Fix `CHAPTER_MUTEXES` Memory Leak, `SqlFragment` O(K²) Concat, `shared_prefs.rs` Write Batching & `HostClient` Lock-Free Path
- **Category:** Memory / Concurrency / I/O | **Impact:** Medium | **Effort:** Low | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/chapter/download_ready.rs:14-26` (unbounded static `HashMap<i32, Arc<AsyncMutex<()>>>` leak!)
  - `rust/core/src/graphql/filter.rs:79-110` (`SqlFragment::and_all` / `or_all` O(K²) string copying)
  - `rust/core/src/shared_prefs.rs:72-122`, `rust/core/src/track/preferences.rs:79-199`
  - `rust/core/src/source/client.rs:151-155, 200-243, 287-305, 353-386, 525-593`
  - `rust/core/src/user/settings.rs:32-34, 42, 296-338`

#### Kotlin/Java Carryover Diagnosis
1. **Unbounded memory leak (`chapter/download_ready.rs:14-26`):** `CHAPTER_MUTEXES` inserts an `Arc<AsyncMutex<()>>` per `chapter_id` and **never evicts it** — leaking memory across all 50,000+ chapters over the server's lifetime.
2. **O(K²) `SqlFragment` joining (`graphql/filter.rs:80-84`):** Reduces predicates via `format!("({}) AND ({})", self.sql, other.sql)`, copying the accumulated SQL string on every iteration.
3. **`shared_prefs.rs` + `TrackerPreferences`:** Holds `Mutex<SharedPrefs>` across full XML serialization + `create_dir_all` + temp write + rename on **every individual `put_string`/`put_bool`** (3–4 disk writes on login!), has no dirty check on unchanged writes, allocates 2 `String`s per entry in `escape()`, and re-parses OAuth JSON from `FileStore` on every tracker API call without a per-user single-flight refresh lock.
4. **`HostClient` (JVM bridge):** Acquires `start_lock` + `state` mutex on every RPC call even when already started, double-serializes + deep-clones `Value` responses, and calls blocking `std::fs::read` on Tokio workers.
5. **`user/settings.rs`:** `USER_SETTINGS` uses `LazyLock<BTreeMap>` for 31 static keys, re-parses `self.default_json` via `serde_json::from_str` on every `default_value()`, and invokes full `hocon::parse` for simple JSON-encoded values.

#### Before
```rust
// rust/core/src/chapter/download_ready.rs:14-26
static CHAPTER_MUTEXES: OnceLock<StdMutex<HashMap<i32, Arc<AsyncMutex<()>>>>> = OnceLock::new();
// Never removes entries!

// rust/core/src/graphql/filter.rs:80-84
pub fn and(mut self, other: Self) -> Self {
    self.sql = format!("({}) AND ({})", self.sql, other.sql);
    self.params.extend(other.params);
    self
}
```

#### After
```rust
// 1. Weak-referenced chapter mutex map (zero memory leak when chapter finishes!) OR fixed striped lock array [AsyncMutex<()>; 64]:
static CHAPTER_MUTEXES: OnceLock<StdMutex<HashMap<i32, std::sync::Weak<AsyncMutex<()>>>>> = OnceLock::new();
fn chapter_lock(chapter_id: i32) -> Arc<AsyncMutex<()>> {
    let mut map = CHAPTER_MUTEXES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = map.get(&chapter_id).and_then(std::sync::Weak::upgrade) {
        return existing;
    }
    if map.len() > 256 {
        map.retain(|_, weak| weak.strong_count() > 0);
    }
    let arc = Arc::new(AsyncMutex::new(()));
    map.insert(chapter_id, Arc::downgrade(&arc));
    arc
}

// 2. O(K) single-allocation SqlFragment::join_all:
pub fn join_all(frags: Vec<Self>, sep: &str) -> Option<Self> {
    if frags.is_empty() { return None; }
    let sql_cap: usize = frags.iter().map(|f| f.sql.len() + sep.len() + 2).sum();
    let param_cap: usize = frags.iter().map(|f| f.params.len()).sum();
    let mut sql = String::with_capacity(sql_cap);
    let mut params = Vec::with_capacity(param_cap);
    for (i, frag) in frags.into_iter().enumerate() {
        if i > 0 { sql.push_str(sep); }
        sql.push('(');
        sql.push_str(&frag.sql);
        sql.push(')');
        params.extend(frag.params);
    }
    Some(Self { sql, params })
}
```
Also: add `batch_update` + dirty-check + in-place `push_escaped` in `shared_prefs.rs`; cache parsed OAuth tokens + per-user refresh mutex in `track/`; add `AtomicU64` generation fast path + `tokio::fs::read` + borrowed `RpcRequest<'a>` in `source/client.rs`.

#### Benchmark & Verification Harness
Verify `CHAPTER_MUTEXES` stays bounded after locking/releasing 10,000 distinct chapter IDs; run `cargo test --manifest-path rust/core/Cargo.toml chapter shared_prefs track source`.

---

### #28. `track/html.rs` Zero-Alloc Entity/Raw-Text Scanner, Typed Tracker JSON & `storage/markup.rs` O(1) Text / Short-Circuit `find_first`
- **Category:** Memory / Algorithm | **Impact:** Low–Medium | **Effort:** Low–Medium | **Status:** Drop-in
- **Locations:**
  - `rust/core/src/track/html.rs:6-43, 73-83, 120-195`, `rust/core/src/track/json.rs:6-123`
  - `rust/core/src/storage/markup.rs:73-77, 139-142`
  - `rust/core/src/pages/mime.rs:55-61`, `rust/core/src/track/anilist.rs:518-522`

#### Kotlin/Java Carryover Diagnosis
1. **`track/html.rs:120-157`:** `skip_raw_text` allocates a full lowercased copy of the remainder of the HTML page on every `<script>`/`<style>` tag; `tag_name` allocates a `String` for every tag; `decode_entity` allocates a `String` for every `&amp;`/`&quot;` just to push into `out` and drop!
2. **`storage/markup.rs:73-77, 139-142`:** `append_text` copies every XML/XHTML text node into *every* ancestor element on the stack ($O(\text{depth} \times \text{text\_size})$ memory amplification on EPUB files!), and `find_first` calls `find_all` (allocating a `Vec` over the full DOM tree) just to take `.next()`.
3. **Minor cleanups:** `pages/mime.rs:55` allocates `extension.to_lowercase()` instead of `eq_ignore_ascii_case`; `track/anilist.rs:518` uses `tracks.remove(0)` instead of `tracks.into_iter().next()`; tracker API parsers use `serde_json::Value` DOM instead of typed `#[derive(Deserialize)]` structs.

#### Before
```rust
// rust/core/src/track/html.rs:120-124
fn skip_raw_text(bytes: &[u8], from: usize, name: &str) -> usize {
    let needle = format!("</{name}");
    let lower = bytes[from..].to_ascii_lowercase();
    let needle_bytes = needle.to_ascii_lowercase().into_bytes();
    ...
}
// rust/core/src/storage/markup.rs:73-77, 139-142
fn append_text(stack: &mut [Element], text: &str) {
    for element in stack { element.text.push_str(text); }
}
pub fn find_first<'a>(roots: &'a [Element], name: &str) -> Option<&'a Element> {
    find_all(roots, name).into_iter().next()
}
```

#### After
```rust
// 1. Zero-allocation case-insensitive raw-text search in track/html.rs:
fn skip_raw_text(bytes: &[u8], from: usize, name: &[u8]) -> usize {
    let mut pos = from;
    while pos + 2 + name.len() <= bytes.len() {
        if bytes[pos] == b'<'
            && bytes[pos + 1] == b'/'
            && bytes[pos + 2..pos + 2 + name.len()].eq_ignore_ascii_case(name)
        {
            return pos;
        }
        pos += 1;
    }
    bytes.len()
}

// 2. Short-circuiting zero-alloc find_first in storage/markup.rs:
pub fn find_first<'a>(roots: &'a [Element], name: &str) -> Option<&'a Element> {
    for element in roots {
        if element.name == name {
            return Some(element);
        }
        if let Some(found) = find_first(&element.children, name) {
            return Some(found);
        }
    }
    None
}
// Append direct text only to `stack.last_mut()` and collect descendant text lazily when `element.full_text()` is called.
```

#### Benchmark & Verification Harness
Benchmark `track::html::html_decode` on a 50 KB AniList/MAL HTML description with `<script>`/`<br>`/entities (expected: 5–10× faster, ~10× fewer allocations) and run `cargo test --manifest-path rust/core/Cargo.toml track storage`.

---

### #29. Consolidate 3,035-Line `settings_types.rs` Boilerplate & Reduce 267 `#[graphql(owned)]` Clones
- **Category:** Structural / Build / Memory | **Impact:** Low–Medium | **Effort:** Medium | **Status:** Drop-in
- **Locations:** `rust/core/src/graphql/api_user/settings_types.rs:1-3035` (largest file in the repo: 99.6 KB, 16 `#[derive(Interface)]`, 267 `#[graphql(owned)]`)

#### Kotlin/Java Carryover Diagnosis
1:1 mechanical translation of Kotlin's `Settings` / `PartialSettings` / `ServerSettings` / `UserSettings` interface hierarchy repeats the same ~65 fields across 16 GraphQL interfaces and 7 objects, marking 267 fields `#[graphql(owned)]` (cloning every `String`/`Vec` field on every GraphQL read) and creating the single largest proc-macro expansion unit in `suwayomi-core`.

#### Before
```rust
// Repeated ~65 fields x multiple interfaces/objects with 267 #[graphql(owned)] attributes
#[graphql(owned)]
pub ip: String,
#[graphql(owned)]
pub web_ui_flavor: WebUIFlavor,
```

#### After
1. Move `graphql/` to its own workspace crate (#23) so `settings_types.rs` only recompiles when GraphQL types change.
2. Replace copy-pasted field/getter/patch lists with a small local `macro_rules! define_settings_fields!` macro (preserving exact GraphQL field names & `schema_metadata_matches_kotlin_fixture` descriptions) and drop `#[graphql(owned)]` on fields not constrained by `#[derive(Interface)]` ownership rules so `async-graphql` borrows `&str`/`&[T]`.

#### Benchmark & Verification Harness
Verify `cargo test --manifest-path rust/core/Cargo.toml schema_root_fields_match_kotlin_schema schema_metadata_matches_kotlin_fixture introspection_parity_tests`.

---

## Tier 4 — ADR-Gated Architectural Optimizations (`[ADR required]`)

These optimizations require an Architectural Decision Record (`rust/DECISIONS.md`) because they modify the WIT extension contract (`engine` version bump), change public `suwayomi-core` / `suwayomi-source-api` Rust types, or opt into experimental Turso engine features.

### #30. `[ADR required]` Typed WIT Records Replacing JSON String RPC in `source-api/wit/extension.wit`
- **Category:** WASM / CPU / Memory | **Impact:** High | **Effort:** High | **Status:** `[ADR required]` (WIT v2 bump, coordinated with `extensions-source`)
- **Locations:**
  - `rust/source-api/wit/extension.wit:29`
  - `rust/source-api/src/call.rs:1-140`, `rust/source-api/src/guest.rs:136-141`
  - `rust/core/src/source/wasm.rs:307-374`

#### Kotlin/Java Carryover Diagnosis
Today, every extension call tunnels JSON through `call: func(source-id: s64, call: string) -> result<string, string>` (host serializes Rust → JSON UTF-8 → copies into WASM linear memory → guest parses JSON → executes → guest serializes JSON → copies back to host → host parses JSON). During a 5,000-manga library update syncing 50,000 chapters (`manga_update`, `prepare_chapters`, `urls`), this runs 4 JSON ser/de passes per call inside single-threaded WASM linear memory!

#### Before
```wit
// rust/source-api/wit/extension.wit:29
export source: interface {
    configure: func(descriptor: string) -> result<_, string>;
    manifest: func() -> result<string, string>;
    call: func(source-id: s64, call: string) -> result<string, string>;
    fetch-image: func(source-id: s64, url: string) -> result<fetched, string>;
    fetch-thumbnail: func(source-id: s64, url: string) -> result<fetched, string>;
}
```

#### After
```wit
// Proposed WIT engine v2 (ADR-033, keep v1 adapter during migration):
interface types {
    record s-manga {
        url: string,
        title: string,
        artist: option<string>,
        author: option<string>,
        description: option<string>,
        genre: option<string>,
        status: s32,
        thumbnail-url: option<string>,
        initialized: bool,
    }
    record s-chapter {
        url: string,
        name: string,
        date-upload: s64,
        chapter-number: f32,
        scanlator: option<string>,
    }
    record page { index: s32, url: string, image-url: option<string> }
}

export source-v2: interface {
    use types.{s-manga, s-chapter, page};
    manga-update: func(source-id: s64, manga: s-manga, fetch-manga: bool, fetch-chapters: bool)
        -> result<tuple<s-manga, list<s-chapter>>, string>;
    page-list: func(source-id: s64, chapter: s-chapter) -> result<list<page>, string>;
    // ... typed methods for popular, latest, search, prepare-chapters, urls ...
}
```

#### Benchmark & Verification Harness
Benchmark `WasmSource::manga_update` returning 1,000 `SChapter`s across a local mock extension component (v1 JSON vs v2 Canonical ABI typed WIT records; expected: 3–6× faster boundary crossing and ~70% less WASM linear memory churn).

---

### #31. `[ADR required]` Zero-Copy `bytes::Bytes` & Streaming `Body::from_stream` Across `pages/`, `rest/`, `download/` & `Source`
- **Category:** Memory / I/O | **Impact:** High | **Effort:** High | **Status:** `[ADR required]` (changes public `suwayomi-core` / `source-api` signatures)
- **Locations:**
  - `rust/core/src/rest/download.rs:46-50` (`archive_bytes` loads full 100 MB CBZ into `Vec<u8>`)
  - `rust/core/src/graphql/http.rs:371, 484` (full backup file loaded into `Vec<u8>`; multipart upload keeps both temp file AND `Bytes` in RAM)
  - `rust/core/src/pages/{cache.rs:16-21, page.rs:46-61, thumbnail.rs:74-112}` (`(Vec<u8>, String)` cloned across `INFLIGHT` coalescing waiters)
  - `rust/core/src/storage/image_response.rs:184-255`

#### Kotlin/Java Carryover Diagnosis
Because the port returns `Result<(Vec<u8>, String), Error>` everywhere (mirroring Kotlin's `Pair<InputStream, String>` materialized to `ByteArray` in tests), concurrent readers downloading CBZ chapters (50–300 MB), exporting/restoring backups (50–200 MB), or coalescing 5 MB manga pages hold multiple full-file copies in heap RAM simultaneously.

#### Before
```rust
// rust/core/src/rest/download.rs:50
let bytes = archive_bytes(&paths, as_cbz, chapter.manga_id, chapter.id)?;
Ok(cbz_response(mime, &file_name, bytes.len() as u64, bytes))
// rust/core/src/pages/cache.rs:16-21
enum InflightOutcome {
    Pending,
    Ready(Arc<(Vec<u8>, String)>),
    Failed,
}
// Waiters do: return Ok((*image).clone());
```

#### After
```rust
// 1. Stream existing .cbz archives & backup files directly via tokio::fs::File + ReaderStream (constant 64 KB RAM!):
use tokio_util::io::ReaderStream;
let file = tokio::fs::File::open(&cbz_path).await?;
let len = file.metadata().await?.len();
let stream = ReaderStream::with_capacity(file, 64 * 1024);
let body = axum::body::Body::from_stream(stream);
// Set Content-Length: len, Content-Type: mime, Content-Disposition: ...

// 2. Replace (Vec<u8>, String) with (bytes::Bytes, Arc<str>) in pages/cache.rs & pages/page.rs:
// Cloning Bytes in INFLIGHT coalescing is an O(1) atomic refcount increment — 0 MB copied!
// Pass Bytes directly to axum::body::Body::from(bytes) with zero extra copy.
```

#### Benchmark & Verification Harness
Run 10 concurrent `GET /api/v1/manga/:id/chapter/:idx/download` requests on a 100 MB CBZ while sampling RSS (`Get-Process suwayomi-server | Select WorkingSet64`): before = >1 GB RSS spike; after = <50 MB steady RSS.

---

### #32. `[ADR required]` `UpdateJob` `Arc<Manga>` Public Field + Turso MVCC (`BEGIN CONCURRENT`) Evaluation
- **Category:** Concurrency / Database / Memory | **Impact:** Medium–High | **Effort:** Medium–High | **Status:** `[ADR required]`
- **Locations:**
  - `rust/core/src/update/model.rs:21-60` (`pub struct UpdateJob { pub manga: Manga, ... }`)
  - `rust/core/src/db/mod.rs` (WAL single-writer vs `PRAGMA journal_mode = mvcc` + `BEGIN CONCURRENT`)

#### Kotlin/Java Carryover Diagnosis
1. **`UpdateJob.manga: Manga`:** Even after eliminating 0-subscriber ticks (#5), every live update event still deep-clones `Manga` ~7× across queue → tracker → status updates because `UpdateJob.manga` is an owned `Manga` instead of `Arc<Manga>`.
2. **Turso WAL single-writer serialization:** Under heavy simultaneous library updates + chapter downloads + GraphQL mutations, WAL mode allows only 1 writer at a time. `rust/research/turso.md` N6 documents Turso's `PRAGMA journal_mode = mvcc` + `BEGIN CONCURRENT`, noting known pre-release gaps in `0.9.0-pre.8` (sibling statements share one txn; checkpoint TRUNCATE blocks).

#### Before
```rust
// rust/core/src/update/model.rs
pub struct UpdateJob {
    pub manga: Manga,
    pub status: JobStatus,
    pub user_id: Option<i64>,
}
```

#### After
1. Change `UpdateJob.manga` to `Arc<Manga>` (updating `update/tests.rs` and GraphQL `update_type.rs`) so queueing, tracking, and broadcasting 5,000 manga performs zero deep clones.
2. **Keep WAL + `PRAGMA busy_timeout = 5000` + short transactions (#1, #2, #11, #16) first.** Only evaluate `PRAGMA journal_mode = mvcc` + `BEGIN CONCURRENT` retry loops once upgrading `turso` past `0.9.0-pre.8` and proving `db/tests.rs` + concurrent write stress tests pass cleanly without MVCC checkpoint bugs.

#### Benchmark & Verification Harness
Run a 30-second concurrent load test (library update + 4 active downloads + 20 req/s GraphQL mutations) comparing WAL+`busy_timeout` vs MVCC (`p99` write latency and `SQLITE_BUSY` retry count).

---

## Unified Benchmark, Profiling & Verification Harness Guide

> [!CAUTION]
> **Standing Safety Rule (`rust/AGENTS.md`):** NEVER run `suwayomi-server` or any benchmark against `%LOCALAPPDATA%\Tachidesk` (your real data dir). Always pass `-Dsuwayomi.tachidesk.config.server.rootDir=<scratch>` (or use `cmd /c record-server-rust.cmd`).

### 1. Recommended Verification Gates (After Every Optimization)
```powershell
# 1. Formatting, strict pedantic clippy (zero unsafe/unwrap/panic), and full unit/integration test suite:
cargo fmt --all -- --check --manifest-path rust/core/Cargo.toml
cargo clippy --manifest-path rust/core/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path rust/core/Cargo.toml

# 2. Release build & 554/554 compatibility replay (from repo root, via Git Bash with MSYS_NO_PATHCONV=1):
cargo build --release --manifest-path rust/app/Cargo.toml
# MSYS_NO_PATHCONV=1 rust-anything app replay . --build "cmd /c record-server-rust.cmd"
```

### 2. Micro-Benchmark Suite (`criterion` dev-dependency in `rust/core/Cargo.toml`)
Add a `[[bench]]` target (`rust/core/benches/hot_paths.rs`) covering all pure-CPU & in-memory DB hot paths so regressions are caught quantitatively:
```toml
# [dev-dependencies] in rust/core/Cargo.toml:
criterion = { version = "0.5", features = ["async_tokio", "html_reports"] }

[[bench]]
name = "hot_paths"
harness = false
```
Key benchmark groups to include in `rust/core/benches/hot_paths.rs`:
1. **`util_natural_sort`**: Sorting 10,000 chapter filenames (`compare_to_case_insensitive_natural_order`) — tracks #10.
2. **`util_chapter_recognition`**: Parsing 10,000 chapter titles (`parse_chapter_number`) — tracks #10.
3. **`backup_50k_roundtrip`**: Encode + Restore + Export of a synthetic 1,000-manga / 50,000-chapter `.tachibk` in `tempfile::tempdir()` — tracks #1, #2, #11.
4. **`graphql_library_2k`**: Full WebUI `mangas(condition: { inLibrary: true })` + DataLoader stats + JSON serialization — tracks #1, #8, #15, #26.
5. **`cbz_pack_and_read`**: Building a 40-page CBZ (`create_cbz_from_dir`) and reading all 40 pages sequentially (`ChapterFiles::get_image`) — tracks #6, #7, #19.
6. **`opds_1k_feed`**: Serializing a 1,000-entry OPDS Atom XML feed + i18n formatting — tracks #20.

Run with:
```powershell
cargo bench --manifest-path rust/core/Cargo.toml --bench hot_paths
```

### 3. Production Profiling Tools (Windows-Friendly)
- **CPU Flamegraphs:** `cargo install flamegraph` → run against a scratch `rootDir` under synthetic HTTP load (`oha` / `wrk`) to confirm zero hot frames in `serde_json::to_value`, `bcrypt`, `flate2`, `ZipArchive::new`, or `encode_utf16`.
- **Heap Allocation Profiling (`dhat-rs`):** Add optional `--features dhat-heap` behind a dev feature flag to measure exact allocation counts & peak bytes for a 50k-chapter backup restore, 5k-manga library GraphQL query, and 40-page CBZ read (ideal for proving #2, #6, #8, #10, #20).
- **Async Blocking Detection (`tokio-console` or heartbeat probe):** Run the 5 ms heartbeat jitter test from #3 while hitting login (`bcrypt`), extension install (`wasmtime`), CBZ download, and backup restore simultaneously — target **< 10 ms max worker jitter**.
- **SQL Query Plan Regression Guard:** Keep the `EXPLAIN QUERY PLAN` test from #1 in `rust/core/src/db/tests.rs` so future GraphQL/OPDS query edits never accidentally re-introduce `SCAN manga` or `SCAN chapter` full-table scans.
