# Delusional architecture pass — working plan

Branch `arch-review-delusional` (worktree `koma-server-arch-delusional`), base `main` at `d3ea01e`. Report: `/tmp/architecture-review-1798028691.html`.

## Goal
Delete >=4,000 lines of pass-through implementation with zero observable behavior change: GraphQL schema metadata/introspection unchanged, SQL text/plans unchanged, error strings byte-identical, every currently passing test still passes, cargo fmt/clippy clean, replay 554/554.

Baseline: cargo test --workspace --no-fail-fast = 863 passed, 6 failed (h2migrate missing H2 jar), 3 ignored. No cargo runs during the edit pass; run at the end.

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

Current measured implementation deletion across the directly targeted files is 1,396 lines (baseline 9,563, current 8,167), excluding generated code and excluding added registry/interface lines elsewhere. This is below the original >=4,000-line aspiration; the verified remaining ceiling is constrained by generated WIT bindings, GraphQL schema-owned field structs, and implementation-specific WASM/APK protocol adapters. Remaining work is final gates and parity verification, not a claim that the entire report is exhaustively implemented.

Formatting checkpoint: cargo fmt --all -- --check passes at 3db9e48.

## Final validation checkpoint

- cargo fmt --all -- --check: clean.
- cargo clippy --workspace --all-targets -- -D warnings: clean after fbf1e3c fixed clone_on_copy in request identity conversion.
- cargo check --workspace: clean at the current source checkpoint.
- cargo test --workspace --no-fail-fast: 731 core tests passed, 6 failed, 2 ignored; config 17 passed; source-api 6 passed; source-host 53 passed and 1 ignored live test; track 53 passed; backup-live, backup-shadow, compact-layout each passed. All six failures are the known missing H2 jar / org.h2.tools.RunScript failures.
- App replay and a separate schema/introspection/SQL-plan parity run were not completed in this environment.
- Graphify traversal was run against the worktree graph before final validation; it mapped request, loader, settings, tracker, source registry, and extension neighborhoods. The graph artifacts are tracked as commit 2480dba; generated cache is not retained.
- Workspace total git diff --numstat d3ea01e..HEAD: +3,095 / -2,238 (net +857). This is a workspace-wide measure, not direct targeted-file subtraction. Direct targeted-file measurement earlier in this document remains 1,396 net deleted lines, so the >=4,000 goal was not met.

## Continued work after initial report

- f739657 added a shared macro for v3-only WIT enum conversions and removed 66 lines of duplicated conversion matches from wasm_v3.rs. Workspace check, fmt check, and Clippy pass at this checkpoint.
- App replay was attempted from an isolated scratch root with the runner's expected rust/app-cases path. Full replay was 27/554. A focused c039-gql-extensions replay reproduces a closed connection/no response. This is not attributed to the architecture changes yet; investigate startup/crash output and confirm baseline before changing behavior. Replay output was restored so no recorded artifacts are modified.
- The graph navigation and source/loader reviews are complete for this continuation. HostSource pass-through consolidation was not applied because the trait-only version would require touching many users while retaining all variant dispatch arms and the public inherent compatibility surface.
- ast-grep is unavailable in this environment (ast-grep: command not found).
- Follow-up replay diagnosis: direct server startup followed by the c039 extensions query causes the suwayomi-worker thread to overflow its stack and abort. This explains the no-response replay family; this environment-level failure remains untriaged against the baseline binary and must not be hidden as expected parity. The replay report was restored after diagnosis. No app cases were edited.
- Latest verification after f739657: cargo fmt --all -- --check, cargo check --workspace, and cargo clippy --workspace --all-targets -- -D warnings pass. Full workspace tests have not been rerun after the small WIT macro change.
