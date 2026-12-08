# Performance plan (PERF)

Source items: `OPTIMIZATIONS.md` (OPT), `OPTIMIZATIONS_CONCURRENCY.md` (CONC), `OPTIMIZATIONS_DEEP.md` (DEEP). Decisions: ADR-033 to ADR-038.
Branch `perf` from `rust-port`; one worktree and branch `perf-<unit>` per unit. Workers run only `cargo check`, `cargo clippy`, `cargo fmt`; the orchestrator merges, builds, tests and replays once per merge.

Rules for every unit:
- Check each cited claim against the code first. A claim that does not hold is dropped and listed in the report, not "fixed".
- A claimed bug (race, leak, deadlock, wrong result) gets a failing test before the fix.
- SQL and index changes carry an `EXPLAIN QUERY PLAN` test.
- 554/554 `app replay` is a hard gate. A change that would need a recorded case edited stops and goes to the user.
- New crates: only those ADR-037 allows.
- Blocking work in an area (bcrypt, ZIP, FS, gzip, JIT) moves off Tokio workers in that area's unit (OPT #3).

Workers: Codex `gpt-6.2-sol` medium on `codex` and `codex_62f012db-…`; Gemini 4 Neon medium on `antigravity` and `antigravity_2`. Four at once.

## Units
| # | Unit | Items | Worker | After | State |
| --- | --- | --- | --- | --- | --- |
| 0 | workspace | OPT #4, #23, #25 | Codex | — | done 2026-12-08 (replay 554/554; split: source-host, config, track — graphql/opds stay in core, cycles; `preserve_order` kept: GraphQL errors serialize via `Value`, retry after #17) |
| 1 | db-schema | migration list (ADR-034); OPT #1 (schema part); DEEP #1, #8; DEEP #26 (db part); OPT #11 (PRAGMAs, `simd`) | Codex | 0 | done 2026-12-08 (replay 554/554; schema v3; turso simd dropped: C-backed) |
| 2 | db-writer | CONC #1; OPT #11 (pool, stmt cache); `TxGuard` in the 7 tx helpers | Codex | 1 | done 2026-12-08 (replay 554/554; 30 s writer admission timeout; persist_wasm_extensions rewritten for writer task) |
| 3 | util | OPT #10; DEEP #18 | Neon | 0 | done 2026-12-08 (replay 554/554; doc fast path broke Kotlin order, exact u64 version used) |
| 4 | opds | OPT #20; DEEP #19; OPT #19 (archive size) | Neon | 0 | done 2026-12-08 (replay 554/554) |
| 5 | track-koreader | OPT #24 (`Tracker`), #28; DEEP #20, #25; CONC #13 | Neon | 0 | done 2026-12-08 (replay 554/554; markup descendant-text change reverted by orchestrator) |
| 6 | webui | OPT #21; CONC #9, #18 | Neon | 0 | done 2026-12-08 (replay 554/554) |
| 7 | atomic-files | CONC #5 | Neon | 0 | done 2026-12-08 (replay 554/554; 2 doc claims false (paths were already atomic)) |
| 8 | http-session | OPT #9; CONC #8; DEEP #11; OPT #27 (`shared_prefs`) | Neon | 0 | done 2026-12-08 (replay 554/554; JWT cache invalidated on logout/password/role) |
| 9 | local-misc | OPT #12, #22; CONC #16, #17; DEEP #17, #21 | Neon | 0 | done 2026-12-08 (replay 554/554; storage/markup.rs removed (dead)) |
| 10 | source-host | OPT #13, #14; CONC #6, #7; DEEP #5 | Codex | 0 | done 2026-12-08 (replay 554/554; wasm disk cache dropped: no safe verify; read_timeout, epoch reset per host call) |
| 11 | pages-media | OPT #6, #31; DEEP #4, #26 (`INFLIGHT`); CONC #10, #15 | Codex | 0 | done 2026-12-08 (replay 554/554; resampler kept for byte parity) |
| 12 | boot-shutdown | DEEP #3, #24; CONC #4 | Codex | 2 | done 2026-12-08 (replay 554/554; TaskScope + CancellationToken, 3-phase shutdown, background boot after listen; restore actor not yet in TaskScope) |
| 13 | backup | OPT #2; DEEP #13; CONC #19; DEEP #9 (`Backup`) | Codex | 2 | done 2026-12-08 (replay 554/554; BackupImporter actor; batched restore; inline version bumps for migration 004) |
| 14 | updater | OPT #5, #32 (`Arc<Manga>`); CONC #3, #12; DEEP #7 (updater) | Codex | 2 | done 2026-12-08 (replay 554/554; actor + watch status; 3 jobs/source at 3 req/s; enqueue acked) |
| 15 | downloader | OPT #7; CONC #2, #11, #20 (`CHAPTER_MUTEXES`); DEEP #7 (downloads) | Codex | 2 | done 2026-12-08 (replay 554/554; CBZ Stored; 64-stripe chapter locks) |
| 16 | write-paths | OPT #15, #16, #17, #18; DEEP #14, #16, #28 (versioning in Rust) | Codex | 2 | done 2026-12-08 (replay 554/554; migration 004 drops version triggers, versioning in Rust; N+1 removed) |
| 17 | graphql-sql | OPT #1 (sargable), #8, #26; DEEP #2, #12, #15, #23 | Codex | 1 | done 2026-12-08 (replay 554/554; merged via graphql-transport; GraphQL depth cap 20) |
| 18 | graphql-transport | CONC #14; DEEP #6, #10; DEEP #9 (`Node`, `Mutation`); OPT #29 | Neon | 0 | done 2026-12-08 (replay 554/554; serde_json preserve_order removed) |
| 19 | wit-v2 | OPT #30 (ADR-036) | Codex | 10 | done 2026-12-08 (replay 554/554; host loads v1+v2; no live v2 component test yet) |
| 20 | layout | DEEP #22, #27; OPT #24 (`Source`) | Codex | all others | done 2026-12-08 (replay 554/554; split 20a/20b; errors boxed, Chapter 240->144 B, MangaData 608->256 B, DownloadChapter 472->64 B; Source enum; backup restore cancelled in shutdown phase 2) |

Left out: DEEP #28 allocator (ADR-037), OPT #32 MVCC (ADR-035), extension migration to WIT v2 (separate run).
