# Delusional architecture pass — working plan

Branch `arch-review-delusional` (worktree `koma-server-arch-delusional`), base `main` at `d3ea01e`. Report: `/tmp/architecture-review-1798028691.html`.

## Goal
Delete >=4,000 lines of pass-through implementation with zero observable behavior change: GraphQL schema metadata/introspection unchanged, SQL text/plans unchanged, error strings byte-identical, every currently passing test still passes, cargo fmt/clippy clean. App replay is a separate original-port workflow and is not an acceptance gate for this architecture pass.

Baseline: cargo test --workspace --no-fail-fast = 863 passed, 6 failed (h2migrate missing H2 jar), 3 ignored. Incremental checks are run throughout the edit pass as requested; the latest full suite is recorded below.

## Moves
1. GraphQL batch loaders (46 impls, 3,030 lines) -> one deep batch module: shared error wrapping, chunking, grouping, fast paths. Biggest deletion, no schema or SQL change.
2. Request identity seam: server middleware resolves once, GraphQL HTTP/WS and OPDS consume it; fix live SimpleLogin divergence explicitly.
3. WIT conversion module: source-api owns domain<->WIT mapping; wasm.rs is protocol selection.
4. Settings registry: key descriptors consumed by GraphQL types, backup, runtime readers; names/descriptions byte-identical.
5. Mirrored trait dispatch: implement Source for HostSource and Tracker for TrackerKind; callers use the trait.
6. Connection/filter copies: node_list owns connection shape and totalCount fast path; CompositeFilter accessor interface.
7. Extension lifecycle: one interface for install/update/uninstall/restore; WASM/APK adapters internal.

## Invariants for every edit
- Do not edit recorded app-cases, waivers, attestations, obligations.
- No comments in code; no unwrap/expect/panic in production; functions <100 lines.
- Preserve SQL strings and error messages exactly.
- Call out genuine bugs separately (SimpleLogin divergence is one).

## Per-move record (fill after each move)
- move 1 before/after LOC, deleted lines, duplicated-window reduction, interface.

## Checkpoint log

- a618b4e: shared GraphQL batch module; loader implementation LOC 2,807 -> 2,018 before formatting follow-up.
- 3e066c9, 8fbece3, b586b80: shared GraphQL node-list connection construction; GraphQL type LOC at current checkpoint 3,577 versus 3,851 baseline.
- 8a3ed7a, 6f74ec1: request identity reuse and compile-boundary fixes; SimpleLogin behavior remains unchanged and is not silently corrected.
- ca460f1: shared WIT conversion module; wasm_v2.rs 697 -> 543 and wasm_v3.rs 555 -> 401.
- 2110c41: TrackerKind implements the shared Tracker and DeletableTracker traits; manager 302 -> 252 lines.
- c58a60d: centralized CompositeFilter tree accessors; seven filter implementations now retain only field-specific SQL.
- 7e545ca: global settings validators now use one authoritative descriptor registry; validation behavior and strings remain unchanged.
- 3db9e48: extension lifecycle action selection is typed once before WASM/APK adapter selection.

The earlier 1,396-line total was not reproducible and should not be used as the net workspace result. Latest reproducible git diff --numstat d3ea01e..HEAD over workspace implementation paths (core, source-api, source-host, track, config, app): 53 files, +1,487/-2,614, net 1,127 lines deleted. This path-based metric includes tests under those paths and excludes docs and graph artifacts. The >=4,000 goal remains unmet by 2,873 lines; architecture work continues.

Formatting checkpoint: cargo fmt --all -- --check passes at 3db9e48.

## Final validation checkpoint

- cargo fmt --all -- --check: clean.
- cargo clippy --workspace --all-targets -- -D warnings: clean after fbf1e3c fixed clone_on_copy in request identity conversion.
- cargo check --workspace: clean at the current source checkpoint.
- cargo test --workspace --no-fail-fast: 731 core tests passed, 6 failed, 2 ignored; config 17 passed; source-api 6 passed; source-host 53 passed and 1 ignored live test; track 53 passed; backup-live, backup-shadow, compact-layout each passed. All six failures are the known missing H2 jar / org.h2.tools.RunScript failures.
- App replay is excluded from this architecture unit by user clarification: it belongs to the original-port workflow. No replay outcome is used as acceptance evidence here. Schema/introspection/SQL-plan parity tests run in workspace tests, but no separate baseline-vs-current parity harness was run.
- Graphify traversal was run against the worktree graph before final validation; it mapped request, loader, settings, tracker, source registry, and extension neighborhoods. The graph artifacts are tracked as commit 2480dba; generated cache is not retained.
- Workspace total git diff --numstat d3ea01e..HEAD: +3,095 / -2,238 (net +857). This is a workspace-wide measure, not direct targeted-file subtraction. Direct targeted-file measurement earlier in this document remains 1,396 net deleted lines, so the >=4,000 goal was not met.

## Continued work after initial report

- f739657 added a shared macro for v3-only WIT enum conversions and removed 66 lines of duplicated conversion matches from wasm_v3.rs. Workspace check, fmt check, and Clippy pass at this checkpoint.
- App replay was initially attempted from an isolated scratch root and surfaced a worker stack overflow; per user clarification this is the original-port workflow, not a gate for this architecture pass. Replay output was restored and no recorded case was modified.
- The graph navigation and source/loader reviews are complete for this continuation. HostSource pass-through consolidation was not applied because the trait-only version would require touching many users while retaining all variant dispatch arms and the public inherent compatibility surface.
- ast-grep is unavailable in this environment (ast-grep: command not found).
- Follow-up confirmed that the c039 query can overflow the worker stack in this run. This belongs to the original-port workflow, is not treated as an architecture gate, and remains a separately observable runtime risk. No app cases were edited.
- Latest verification after the WIT and loader changes: fmt, workspace check, and Clippy pass. Workspace tests: 863 passed, 6 failed, 3 ignored; all six are h2migrate missing org.h2.tools.RunScript, matching the baseline failure family.


## Continued implementation checkpoint (user clarified replay scope)

- 8f29f39 consolidates another grouped loader collection loop (user lists) through batch policy; b7b8a93 consolidates nullable extension counts; 08d7aff moves the chunking macro into loaders::batch beside row collection. Production SQL strings and mapping closures stay in loader modules.
- b3ffb73 consolidates the guest v3 enum mappings; f3687a6 places the reusable enum conversion macro in source-api and shares it between guest and host. This removes duplicated conversion policy across generated WIT bindings while preserving explicit variant mappings.
- Source-only net deletion at this checkpoint is historical; the latest measurement is in Current status inventory. The 4,000-line objective remains open.
- Latest full test output, verbatim summary lines: config 17 passed; core 732 passed, 6 failed, 2 ignored; three integration targets each passed; source-api 6 passed; source-host 53 passed, 1 ignored; track 53 passed. All six failures are missing H2 RunScript, known in baseline. Clippy and fmt are clean.
- Remaining planned work is still implementation, not replay: authoritative settings registry, request-identity ownership cleanup, source dispatch review, broader GraphQL connection/filter deduplication, and moving extension lifecycle selection/dispatch behind a suitable extension-layer seam. Continue with behavior-preserving edits and measure each.

- 307f75b moves lifecycle action selection from the GraphQL module into core/src/extension/lifecycle.rs, retaining update > install > uninstall precedence. The GraphQL extension-store mutation test and new selection unit test passed; cargo check, fmt, and clippy are clean.
- 043baa9 centralizes the 22 empty-key fast paths in a batch macro. The GraphQL loader end-to-end test passed; cargo check, fmt, and clippy are clean.
- Latest full workspace test run after these commits: 864 passed, 6 failed, 3 ignored. Raw per-target lines: config 17 passed; core 732 passed, 6 failed, 2 ignored; integration targets 1 passed each; source-api 6 passed; source-host 53 passed and 1 ignored; track 53 passed. Six failures remain missing H2 RunScript.
- Outstanding move scope remains broad.


## Current status inventory

Completed consolidation slices: loader connection/error/map/group/count helpers, shared chunking and empty-key policy; GraphQL connection constructor macro and composite-filter tree accessors; request-resolved user reuse in GraphQL HTTP/WS and OPDS; host and guest WIT shared conversion macros; TrackerKind trait dispatch; global-validator descriptors; extension action selection moved to extension core.

Still incomplete vs the report's deep-module targets: settings remain a validator-only registry rather than one owner of all settings metadata and conversions; loader-specific SQL/mapping remains in nine files; request identity still has transport fallbacks and GraphQL's separate auth model; WIT aggregate/domain conversion duplication remains beyond enums; extension lifecycle's WASM/APK operation dispatch, backup restore, and boot registration are not unified; source HostSource forwarding remains inherent rather than a trait implementation. No verified ceiling is asserted. Replay is out of scope per the user's correction.

- Latest loader policy checkpoint: 6859466 centralizes key-presence collection and removes another row loop; 48a827a centralizes a specialized row-fold loop. The focused loader integration test, workspace check, fmt, and Clippy pass. Latest current source measurement: 53 files, +1,343/-2,512, net 1,169 removed.

- affdb80 reuses the generic batch count collector for manga-per-category counts; category loader integration test and Clippy pass. The remaining raw SQL row loops found by source scan are loader-specific aggregation paths rather than repeated empty/group/count templates.

- e188f11 removes GraphQL HTTP copies of header parsing, cookie extraction, and WebSocket-upgrade detection by reusing server request primitives. GraphQL HTTP response tests passed; check, fmt, and Clippy pass.
- 3c8f00f centralizes the final direct loader query/first-row loop; subsequent scan finds no direct query row iteration in the nine loader files. Loader end-to-end test passed.

- 9e73813 removes a redundant GraphQL JWT-cache check because the shared verify_jwt path already owns that cache. dda4603 routes standalone GraphQL fallback resolution through user::jwt::get_user_from_context, keeping the middleware-resolved path and preserving the transport fallback. GraphQL test suite: 163 passed, 2 ignored; token-source unit test passed; check, fmt, and Clippy passed.


## Latest implementation and verification checkpoint

- 426e686 adds a shared source-api macro for bidirectional ContentAccess conversion, including the payload-bearing Scheduled case, and uses it on guest-v3 and host-v3. This is 3 files, +21/-34 (13 net removed). cargo check --workspace, fmt check, and Clippy passed; the matching host filter selected zero tests, and the source-api round-trip test passed. The wasm32 guest target was not checked: rustup is unavailable in this environment.
- d804a3e moves GraphQL extension install/update/uninstall adapter dispatch and package URL selection into core/src/extension/lifecycle.rs; the GraphQL mutation retains action selection and maps extension-domain errors to GraphQL errors. This commit is +127/-72 across two files (net +55), trading raw LOC for a deeper lifecycle interface. Workspace check, fmt check, and Clippy passed. The action-selection test and focused GraphQL tests pinned_store_apk_only_extension_routes_to_apk_install, store_extension_with_jar_url_prefers_jar_over_apk, and extension_and_store_mutations passed; an earlier extension_mutation filter selected zero tests.
- Latest full workspace tests after these changes: suwayomi-config 17 passed; suwayomi-core 732 passed, 6 failed, 2 ignored; integration targets backup-live, backup-shadow, and compact-layout each passed; source-api 6 passed; source-host 53 passed, 1 ignored; track 53 passed. Exact failing tests: falls_back_to_next_java_candidate_when_earlier_candidate_fails, migrates_m0065_stable_database_row_for_row_against_upstream, migrates_m0065_with_default_admin_credentials_when_blank, migrates_m0066_and_m0067_preview_databases_without_chapter_koreader_hash, migrates_the_original_database_row_for_row, and rejects_h2_versions_below_m0065_and_above_m0068; all report missing org.h2.tools.RunScript.
- Latest fmt check and workspace Clippy passed before the full test run. Application replay remains out of scope.
- Remaining major incomplete moves: full settings metadata/serialization registry; source dispatch; aggregate WIT conversions; broad extension restore/boot lifecycle ownership; loader semantics/performance review and independent baseline parity checks. No completion or 4,000-line target claim is made.

## Move 4 settings registry

The four settings files fell from 5,049 to 2,109 lines. Including the new macro crate and core manifest, this step removes 2,607 net lines under the implementation paths. The registry declares 102 keys in server GraphQL order. User indices preserve the separate user schema order. Backup indices preserve export read order for both scopes. The legacy authentication, repository migration and SyncYomi safety rules remain explicit in the handlers. The SDL and serialized response to the recorded introspection query matched the pre-change bytes.

Formatting and workspace Clippy passed. The focused core run passed 271 tests with 2 ignored. With CI's H2 2.4.240 JAR, the full workspace passed 867 tests with 3 ignored and 5 H2 migration failures. The pre-change core test binary reproduced the same five missing ALT_TITLES errors with that JAR. The implementation paths since d3ea01e now total 60 files, +2,213/-5,947, net 3,734 removed.

## Move 3 aggregate WIT conversions, Step 2

The v3 host reuses the v2 host's generated common WIT interface through Wasmtime's `with` mapping. Both now use one filter decoder and change encoder. The source API shares record mappings, preference variants, memo handling, and v3 manga, chapter and page conversions across guest and host. The guest moves fields and the host borrows inputs. The v2 defaults, v3 related manga and guest filter traversal remain explicit. The WIT schema has no notification record.

At parent `3fa172c`, the implementation paths measured +2,235/-5,948, net 3,713 removed after the settings follow-up. This step changes seven implementation files by +450/-984, net 534 removed including the new v3 regression test. Reproduce the cumulative count with `git diff --numstat d3ea01e..HEAD -- core source-api source-host track config app`. The 62 files total +2,529/-6,776, net 4,247 removed. This exceeds the line-count goal by 247. Other architecture moves remain open.

Formatting and workspace Clippy passed. Focused tests passed for source-api (6) and source-host (54), with one live test ignored. Direct check and Clippy passed for the guest on `wasm32-unknown-unknown`. The installed toolchain lacks `wasm32-wasip2`. The initial wasm32 check exposed an unresolved self-crate reference for ContentAccess at the parent revision, now resolved through the shared macro. The extra `cargo test --workspace` run stopped at the six known H2 migration failures (734 core passed, 2 ignored) before the final tracker binding rename for wasm32 Clippy.

## Move 7 extension lifecycle, Step 3

GraphQL mutations now use the extension lifecycle exports for package actions, external uploads, pinning, automatic installation and background reconciliation. Boot still loads extensions concurrently with database opening. After backfill it persists WASM manifests before registering APKs, excluding the same WASM package names. The backup restore implementation and test moved unchanged into the lifecycle module. The old public backup handler path remains available through a re-export.

Compared with `dac73ef`, this step changes eight implementation files by +99/-67, net 32 added. Reproduce the cumulative count with `git diff --numstat d3ea01e..HEAD -- core source-api source-host track config app`. The 67 files total +2,618/-6,833, net 4,215 removed.

Formatting and workspace Clippy passed. The extension filter passed 58 tests with one ignored because no built extension was available for `WASM_PACKAGE`. The backup filter passed 51 unit tests and two integration tests. All 13 bootstrap tests passed. The additional `cargo test --workspace` run passed 17 config tests and stopped after 734 core passes, two ignored tests and the same six H2 migration failures as Step 2. Java could not load `org.h2.tools.RunScript`.
