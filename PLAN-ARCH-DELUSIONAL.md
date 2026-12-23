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
