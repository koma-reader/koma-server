# turso crate as the app database (ADR-009)

Researched 2026-12-04. Crate: `turso` latest **0.9.0-pre.8** (2026-12-02), latest stable 0.8.4
(crates.io API `/api/v1/crates/turso`). All turso claims below are from tag `v0.9.0-pre.8` unless noted.
Original code paths are relative to `server/src/main/kotlin/suwayomi/tachidesk/`.

## 1. What the schema and queries need

| # | Need | Where in the original |
|---|------|-----------------------|
| N1 | FKs with ON DELETE CASCADE (every `reference(...)` is CASCADE, no other option used) | `manga/model/table/ChapterTable.kt:37`, `CategoryMangaTable.kt:15-17`, `global/model/table/UserSettingsTable.kt:14`, … (rg `ReferenceOption\.` → only CASCADE) |
| N2 | Composite unique indexes, plain indexes | `CategoryMangaTable.kt:20` (user,category,manga), `MangaUserTable.kt:33`, `ChapterUserTable.kt:34`, `TrackRecordTable.kt:32`, `*MetaTable.kt` (user,ref,key), `UserCodeTable.kt:29` (non-unique), `migration/M0061_CreateForeignKeyIndexes.kt`, `M0067_AddChapterIndexes.kt` |
| N3 | Upsert keyed on a unique index (`upsert`/`batchUpsert`) | `manga/impl/Library.kt:54,63`, `manga/impl/Chapter.kt:564,587,694`, `manga/impl/CategoryManga.kt:79`, `manga/model/table/TrackSearchTable.kt:47`, `server/settings/UserSettings.kt:93`, `global/impl/sync/SyncManager.kt:728`, `manga/impl/extension/Extension.kt:534` |
| N4 | Row triggers (BEFORE INSERT/UPDATE that rewrite NEW; AFTER UPDATE/INSERT/DELETE that update other tables) | H2: Java classes in `server/database/trigger/SyncYomiTriggers.kt`; DDL `migration/M0066_AddUsers.kt:164-216`; Postgres PL/pgSQL twin `M0066_AddUsers.kt:218-` |
| N5 | Transactions, nested transactions (savepoints) | `server/database/DBManager.kt:94` (`useNestedTransactions = true`), `server/database/DBTransaction.util.kt:14-45` |
| N6 | Concurrent writers (Hikari pool, many coroutines writing: downloads, updater, GraphQL) | `DBManager.kt:41-77` (pool size from `hikariMaxPoolSize`) |
| N7 | Case-insensitive match: `ILIKE ... ESCAPE`, `lower(col) LIKE`, `lower(col) = ` | `graphql/queries/filter/Filter.kt:38-90`, `opds/repository/MangaRepository.kt:339-350`, `server/ServerSetup.kt:518`, `server/user/UserCodeService.kt:225` |
| N8 | `IS [NOT] DISTINCT FROM` | `graphql/queries/filter/Filter.kt:93-140` |
| N9 | EXISTS / NOT EXISTS subqueries, CASE, COALESCE, CAST, count/max, LIMIT-1 correlated subqueries (no window functions) | rg over `graphql/`, `manga/impl`; `graphql/server/primitives/FirstRowPerPartition.kt:26-39` |
| N10 | Generated ids returned after insert | `insertAndGetId` in `graphql/mutations/CategoryMutation.kt:461`, `server/user/UserCodeService.kt:146,355` |
| N11 | JSON stored as text only (no SQL JSON functions) | `manga/model/table/columns/JsonObjectColumn.kt` (encode/decode in app) |
| N12 | Types: INT/BIGINT ids, `float` (chapter_number), `double`, `bool`, `varchar(n)`, unlimited varchar | `ChapterTable.kt:18-38`, `MangaTable.kt`, `TrackSearchTable.kt:29-31`, `columns/TruncatingVarCharColumn.kt` |
| N13 | ALTER TABLE forms used by migrations: ADD COLUMN [IF NOT EXISTS], DROP COLUMN, ALTER COLUMN (type/length), RENAME COLUMN, ADD/DROP CONSTRAINT (FK, UNIQUE), SET SCHEMA | rg `ALTER TABLE` in `server/database/migration/` (22× ADD COLUMN IF NOT EXISTS, 14× DROP CONSTRAINT IF EXISTS, 8× ADD CONSTRAINT FK/UC, ~12× ALTER COLUMN) |
| N14 | RETURNING | not used (rg `returning|insertReturning` → no hits) |
| N15 | Explicit isolation level | not set anywhere (rg `isolation|TRANSACTION_` → no hits) |

## 2. Each need against turso 0.9.0-pre.8

Source for "COMPAT" = https://github.com/tursodatabase/turso/blob/v0.9.0-pre.8/COMPAT.md ; "manual" = https://github.com/tursodatabase/turso/blob/v0.9.0-pre.8/docs/manual.md

| Need | turso | Source |
|------|-------|--------|
| N1 FK + CASCADE | **Supported**, per-connection `PRAGMA foreign_keys` (as SQLite); delete/upsert paths run FK actions | COMPAT l.237-242 (`PRAGMA foreign_keys` ✅, `foreign_key_check` ✅, `defer_foreign_keys` ✅); `core/translate/pragma.rs` (`set_foreign_keys_enabled`), `core/translate/delete.rs`, `core/translate/upsert.rs`; conformance test `sqlite/conformance/sqlite-sqltests/trigger_fk_cascade.sqltest` |
| N2 indexes / unique | **Supported** (COMPAT: CREATE INDEX ✅, DROP INDEX ✅). The manual still says "Indexes are currently experimental … not enabled by default" — stale text contradicting COMPAT; verify with a test | COMPAT l.114,122; manual l.292,341 |
| N3 upsert | **Supported**: `INSERT … ON CONFLICT (UPSERT)` ✅ | COMPAT l.130-131 |
| N4 triggers | **Supported** for tables: CREATE/DROP TRIGGER ✅; INSTEAD OF (views) ❌ (unused). `PRAGMA recursive_triggers` ❌ (cannot be turned on; matches SQLite default off). `changes()`/`total_changes()` partial: "still need to support update statements and triggers" | COMPAT l.117,124,157,270,346,393 |
| N5 transactions / savepoints | **Supported**: BEGIN/COMMIT/ROLLBACK, SAVEPOINT, RELEASE ✅. **Partial**: only one active write statement per connection; SAVEPOINT/RELEASE/ROLLBACK TO return SQLITE_BUSY while a write statement is active; a write statement dropped mid-way inside BEGIN makes the txn rollback-only | COMPAT l.111,133,137,160-201 |
| N6 concurrent writers | **Partial**. WAL (default): one writer at a time, others get SQLITE_BUSY (busy_timeout ✅). MVCC journal mode (`PRAGMA journal_mode = mvcc`) adds `BEGIN CONCURRENT` with row-level conflict detection (snapshot isolation, SQLITE_BUSY on write-write conflict, app must retry). MVCC has extra gaps (sibling statements share one txn; checkpoint TRUNCATE blocks). Multi-process WAL is experimental | manual l.164-227, 579-630, 112-119, 159; COMPAT l.203-213, 224 |
| N7 case-insensitive | **Partial**: LIKE ✅, `like(X,Y,Z)` (ESCAPE) ✅, lower()/upper() ✅; no ILIKE (SQLite has none either). COLLATE partial: built-ins only, **unknown collation names silently fall back to default**; no custom collations | COMPAT l.140,325-326,360-366,401,745-753 |
| N8 IS DISTINCT FROM | **Supported** | COMPAT l.331 |
| N9 subqueries etc. | **Supported**: (NOT) EXISTS, IN (SELECT), CASE, CAST, scalar subqueries; row-value subquery `(x,y) = (SELECT…)` ❌; `agg() FILTER (WHERE)` ❌; window functions partial (unused) | COMPAT l.154,321-336 |
| N10 generated ids | **Supported**: RETURNING ✅, `last_insert_rowid()` ✅; AUTOINCREMENT parity with SQLite | COMPAT l.135,358,156 |
| N11 JSON | **Supported** (all json_* except json_tree partial) — not needed | COMPAT l.499-539 |
| N12 types | SQLite type affinity (file format fully supported). **Text must be valid UTF-8** (invalid bytes become U+FFFD on blob→text) | COMPAT l.79-101 |
| N13 ALTER TABLE | ALTER TABLE ✅ = SQLite's forms only (ADD/DROP/RENAME COLUMN, RENAME TABLE). No ALTER COLUMN, no ADD/DROP CONSTRAINT, no schemas (`schema.table` partial) | COMPAT l.108, 318; SQLite grammar https://www.sqlite.org/lang_altertable.html |
| N14/N15 | n/a | — |
| `%` operator | **Missing** (`%`, `!<`, `!>` unsupported). Server uses `%` only in Kotlin, not SQL (`opds/impl/OpdsEntryBuilder.kt:143`, `manga/impl/ChapterDownloadHelper.kt:106`) | COMPAT l.320 |
| Mixed SQLite+turso processes | not supported (only one engine opens the file at a time) | COMPAT l.71 |

API shape (bindings/rust/README.md at tag): async only; `Builder::new_local(path).build().await`, `db.connect()`,
`conn.execute/query/prepare`; values via `row.get_value(i)`. Default features: `mimalloc, fts, simd, tls-aws-lc`
(`bindings/rust/Cargo.toml` features block) — `tls-aws-lc` only matters with `sync`; turn defaults off and pick
`mimalloc, simd` to keep the build pure Rust (aws-lc-rs needs CMake). The README install snippet still says
`turso = "0.4.3"` (stale). No pool is provided; one `Database`, many `Connection`s.

## 3. libsql as fallback

`libsql` 0.10.0 (2026-10-13), "The libSQL database library", an open-contribution **fork of SQLite (C)** by the same
company (crates.io API; https://github.com/tursodatabase/libsql README). It is real SQLite, so N1-N13 behave exactly
like SQLite 3 (triggers, FKs, upsert, savepoints, multiple active statements per connection). Cost: C compiler
needed for all six targets (ADR-007), not pure Rust, and its writer model is SQLite WAL (one writer). It has no
`BEGIN CONCURRENT` in the local mode documented by the turso manual. Nothing in section 2 is a hard gap, so libsql is
only needed if the trigger/savepoint tests in "Recommendation" fail.

## 4. One-time H2 → turso migration

Facts:
- Original pins H2 **2.4.240** (`gradle/libs.versions.toml:76`, `server/build.gradle.kts:56`); DB file is
  `<dataRoot>/database.mv.db` (`DBManager.kt:56`, `server/database/H2Migration.kt:44-46`).
- The original already shells out to a downloaded JVM tool for H2 version upgrades (`H2Migration.kt:31-37`,
  manticore H2MigrationTool + H2 jars from Maven) — same pattern works here.
- `SCRIPT TO 'file.sql'` dumps DDL+data as **H2-dialect SQL** (CREATE CACHED TABLE, MERGE/identity syntax, Java trigger
  CALL clauses) — not loadable by SQLite as-is. https://h2database.com/html/commands.html#script
- `CALL CSVWRITE('t.csv', 'SELECT * FROM T', 'charset=UTF-8 …')` writes one table per CSV with header row;
  options include the NULL string and quoting. https://h2database.com/html/functions.html#csvwrite
- Both can run headless with `java -cp h2-2.4.240.jar org.h2.tools.Shell -url jdbc:h2:<dataRoot>/database -sql "…"`
  (H2 tools: https://h2database.com/html/tutorial.html#command_line_tools).

Proposed path (smallest): Rust creates the final turso schema (section 5) in a new file; a JVM step runs
`CSVWRITE` once per table (list from `INFORMATION_SCHEMA.TABLES`, excluding the migration-bookkeeping table
of exposed-migrations); Rust reads each CSV and inserts in FK order (users → source/extension → manga → chapter →
category → join/meta/track tables) inside one transaction with `PRAGMA foreign_keys=OFF`, then runs
`PRAGMA foreign_key_check` and `PRAGMA integrity_check` (both ✅ COMPAT l.240,253) before switching. Keep
`database.mv.db` untouched as the rollback.

## 5. Semantic traps

1. **Do not replay the 68 migrations.** They use H2/Postgres-only ALTERs (ALTER COLUMN, ADD/DROP CONSTRAINT, SET
   SCHEMA) that SQLite/turso cannot run (N13). Create the final schema once; version it from 1 in the Rust app.
2. **Upsert conflict target must match a unique index exactly.** `Library.kt:63` upserts CategoryManga on
   `(manga, category)` but the only unique index is `(user_id, category, manga)` (`CategoryMangaTable.kt:20`).
   H2 `MERGE … KEY` accepts it; SQLite `ON CONFLICT(manga, category)` errors ("does not match any PRIMARY KEY or
   UNIQUE constraint"). Use the full 3-column target. Check every upsert in N3 the same way.
3. **BEFORE triggers cannot assign NEW in SQLite.** All H2 sync triggers (`SyncYomiTriggers.kt:12-100`,
   `InsertCategoryUidTrigger` l.198) mutate `newRow`. Port as `AFTER` triggers doing
   `UPDATE t SET version = version + 1 … WHERE id = NEW.id` (recursive triggers are off and cannot be turned on in
   turso, so the inner UPDATE does not re-fire itself, but *other* UPDATE triggers on that table do fire), or move the
   logic into the Rust write path. Firing order of several BEFORE triggers on one table is H2-specific; Postgres
   relies on alphabetical order (`M0066_AddUsers.kt` comment above `update_manga_user_last_modified_at`).
   `InsertCategoryUidTrigger` needs a positive random i64: SQLite `random()` is signed — use
   `abs(random())` (min value edge) or generate in Rust.
4. **LIKE is case-insensitive for ASCII in SQLite; H2 LIKE is case-sensitive.** GraphQL `like`/`startsWith`/
   `endsWith` (case-sensitive) would silently become insensitive. Use `GLOB` (✅ COMPAT l.327) or
   `PRAGMA case_sensitive_like` (turso: "Not Needed / deprecated", l.227 — so not available) for those; map
   `ILIKE` to `LIKE`. SQLite `lower()`/LIKE fold **ASCII only**; Kotlin `lowercase()` and H2 ILIKE fold Unicode —
   non-ASCII titles/usernames (`ServerSetup.kt:518`, `MangaRepository.kt:339-350`) match differently. Fold in Rust
   (`to_lowercase`) before binding and store a folded column if exact parity is needed.
5. **ESCAPE**: `Filter.kt:49-54` emits `ESCAPE` only when the `LikePattern` carries an escape char; SQLite LIKE has
   no default escape character either, so keep the same rule (escape char not checked per filter).
6. **Floats**: `chapter_number` is H2 `REAL` (32-bit); SQLite REAL is 64-bit. Store/read as f32 → f64 → f32 so
   JSON shows `1.1`, not `1.100000023841858` (ADR-003 compares JSON).
7. **Booleans** are 0/1 integers; H2 CSV writes `TRUE`/`FALSE` — convert on import. `IS DISTINCT FROM` on bool
   filters still works on 0/1.
8. **varchar(n) is not enforced** by SQLite affinity. `truncatingVarchar` truncates in app code (keep that), but plain
   `varchar(2048)` (url, thumbnail_url, real_url) would make H2 fail and turso accept. Decide: enforce in Rust or accept.
9. **Id reuse**: without `AUTOINCREMENT`, SQLite reuses the max rowid after deleting the last row; H2 identity does not.
   Ids are client-visible (GraphQL, backups) — declare `INTEGER PRIMARY KEY AUTOINCREMENT` and seed
   `sqlite_sequence` from H2's current identity values after import.
10. **Foreign keys are off per connection by default** (SQLite rule; turso keeps it as a per-connection pragma):
    every new `Connection` must run `PRAGMA foreign_keys = ON` or CASCADE silently stops.
11. **Writers**: H2 MVStore allows concurrent writers on a pool; turso WAL gives SQLITE_BUSY to the second writer.
    Either one writer connection behind a mutex/queue (simple) or MVCC + `BEGIN CONCURRENT` + retry loop.
    Also: finish/reset each write statement before the next one or before SAVEPOINT on the same connection
    (COMPAT l.160-201); with async Rust, a dropped future mid-write makes the txn rollback-only.
12. **Nested transactions**: `nestedDbTransaction` rolls back only the inner part → map to SAVEPOINT/ROLLBACK TO;
    `dbTransaction` joins the outer one (no savepoint).
13. **Text must be UTF-8**; H2 strings are UTF-16 Java strings — lone surrogates from scraped data cannot be stored
    in Rust `String`; the importer must replace them (lossy, log it).
14. **Collation names are not validated** (unknown → default) — a typo in COLLATE NOCASE goes unnoticed.
15. `changes()` ignores updates/trigger effects (COMPAT l.346) — use the rows-affected value from `execute` instead.
16. Identifier case: H2 upper-cases unquoted names (`MANGA`, `CHAPTER`); SQLite matches names case-insensitively —
    fine, but CSV headers come out upper-case.

## 6. Recommendation

Keep ADR-009 (`turso = "=0.9.0-pre.8"`, `default-features = false, features = ["mimalloc", "simd"]`): every need
N1-N13 is supported or has a clean SQLite-style rewrite; nothing in the schema hits a turso-only gap (window
functions, `%`, FILTER, INSTEAD OF are unused). Before porting repositories, write one small Rust test against
turso that proves the four risky bits: (a) ON DELETE CASCADE with `PRAGMA foreign_keys=ON`, (b) the AFTER-trigger
version bump from trap 3 including the "other trigger fires" case, (c) SAVEPOINT/ROLLBACK TO inside BEGIN,
(d) upsert on every N3 conflict target. If (a)-(c) fail, switch to `libsql` with a new ADR. Use WAL mode with a
single writer connection plus a small read pool first; consider MVCC only if write contention shows up.
For data: one-time JVM `CSVWRITE` export + Rust importer (section 4), with the traps 6, 7, 9, 13 handled in the
importer.
