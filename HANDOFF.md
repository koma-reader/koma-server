# Handoff — 2026-12-11

Load the rust-anything skill (whole-app guide) and read [AGENTS.md](AGENTS.md), [MAP.md](MAP.md), [DECISIONS.md](DECISIONS.md) (ADR-030 is the current plan), then this file.

## Release v0.2.0 (2026-12-11)
- Tagged v0.2.0 (APK bridge, ADR-040). `app replay` was not run for the ADR-040 units: this repo has no `record-server-rust.cmd`.

## APK bridge (ADR-040, 2026-12-11)
- Opt-in JVM host runs keiyoushi/Tachiyomi APK extensions beside WASM ones. Host source: prototemp `extensions/host/`, released as `host-v0.1.1` (pinned in `source-host/src/jvm_runtime.rs`).
- The JRE (Adoptium 21), the host jar and the Suwayomi jar download into `<rootDir>/bin/` on first APK install; the JVM starts lazily and stops after `extensionHostIdleMinutes` (default 10).
- Verified live on Windows and on myvps (MangaDex; MangaGeko through FlareSolverr). FlareSolverr settings are read when the JVM starts.
- Open: live VPS koma (port 9119) not upgraded; `~/koma-test` (430 MB) left on myvps; WebView unsupported (-32004); Docker/Nix/macOS untested; a debug build overflowed its stack on repeated fetchExtensions.

## Performance run (2026-12-08, branch `perf`)
- Plan and per-unit state: `PERF-PLAN.md`; decisions ADR-033..038. Workers are T3 threads (Antigravity Neon medium; Codex hit its limit 04:20Z). Orchestrator merges into `perf`, gates, replays.
- Done 2026-12-08 (replay 554/554): all units 0–20. Plan complete.
- T3 bases worktrees on `port/perf`: push `perf` before starting a thread.
- `perf` is not merged into `rust-port`: the extensions repo pulls `source-api` from `rust-port`, and `source-api` on `perf` now builds engine-2 (WIT v2) packages.

## ⚠️ Needs the user
- **Rotate secrets** (incident 2026-12-04): `CLAUDE_CODE_MESSAGING_TOKEN`, `FETCHDECK_RD_TOKEN`, the opencode service password.
- Waive/attest/bind obligations, edits to recorded cases (`app-cases/`), and installing toolchains are the user's calls.
- **Never run the server on the real data dir** (`%LOCALAPPDATA%\Tachidesk`). Replay only with `--build "cmd /c record-server-rust.cmd"`; manual runs pass `-Dsuwayomi.tachidesk.config.server.rootDir=<scratch>` (quoted in PowerShell). A bare-exe replay rewrote the user's server.conf twice; restored from `E:\dl\server.conf`, damaged copies in `E:\dl\damaged-2221\`.

## Where it stands
- Pure Rust server, no JVM, replay 553/553, obligations clear (ADR-027..029).
- Extensions (ADR-030, ext repo ADR-019) are separate WASM components:
  - Interface: `source-api/wit/extension.wit` (import `http.send`; export `manifest`, `call` with a JSON `Call`, `fetch-image`, `fetch-thumbnail` returning bytes). Guest glue: `source-api/src/guest.rs` (`export_extension!`), shared envelope `source-api/src/call.rs`.
  - Host: `core/src/source/wasm.rs` (wasmtime 51, WASI with no files/env/sockets, HTTP via `HostHttp`), loader `core/src/source/wasm_extensions.rs` reads `<rootDir>/extensions/*.wasm` at startup and fills the `extension`/`source` tables.
  - Store install (ADR-030 "Store format"): `core/src/extension/install.rs` pins a signed store on `addExtensionStore`, and `updateExtension` install/update/uninstall verify signature + `sequence` + sha256, write/remove `<rootDir>/extensions/<pkg>.wasm` and (un)register its sources live. GraphQL e2e: `cargo test --lib installs_and_uninstalls_a_signed_wasm_extension -- --ignored` with `WASM_PACKAGE=<.wasm>`.
  - Theme engines (ADR-030 "Theme engines"): `configure(descriptor)` in the WIT, `export_engine!` in source-api, sites loaded from `extensions/<pkg>.json` + `engines/<sha>.wasm`; pilot yiimanga (8 sites as JSON, live-verified). The theme wave runs from the extensions repo (`rust/agents/engine-brief.md`). Wave done 2026-12-06: 15 theme engines (15, ~370 sites) merged in the extensions repo and live-verified through the store install path; Second wave 2026-12-06: 19 more engines plus 56 left-out madara/mangathemesia/yiimanga sites, 574 store packages, one site per engine browsed live; hentaifox now ships through the galleryadults engine. Left: sites blocked by Cloudflare or nondeterministic originals (ext repo MAP "Blocked"), pizzareader as JSON.
  - The server repo has no dependency on the extensions repo (path deps, `rust_ports.rs`, CI checkout removed).
- Extensions repo (`D:/Documents/Github/extensions-source`, yeetologist/suwayomi-extensions-rs, branch `rust-port`): `ext-common` takes `suwayomi-source-api` from this repo by git (branch rust-port), so push the server first, then `cargo update` there. Build: `cargo build -p hentaifox -p comix --target wasm32-wasip2 --release` → `D:/cargo-target/wasm32-wasip2/release/*.wasm`.
  - comix.wasm: verified live (popular, 28 entries) via `core/tests/wasm_live.rs` (ignored; `WASM_EXTENSION_DIR=<dir with .wasm>`). The key now comes from `secure-*.js`, read by QuickJS inside the wasm; upstream Kotlin moved to a WebView for this.
  - The 15 other crates are empty and their test files do not compile (pre-existing); ports stay paused until the store works.

## Next (ADR-030 order)
1. Extensions repo CI: build every `.wasm`, sign the index (key only as a CI secret), deploy to GitHub Pages (fetchdeck `plugins-publish.yml` pattern).
2. Move `source-api` to its own repo and the extensions repo to its own org.
3. `sites.rs` theme descriptors to JSON; then resume the 15 crates.
- Gaps: the only test that loads a real `.wasm` is the ignored live one; a trapped extension stays broken until restart; no fuel/time limit; image conversion; EPUB/RAR local pages; H2 migration needs the jar (ADR-025).

## Prompt for a new session
> Continue the Suwayomi Rust port. Repo D:/Documents/Github/Suwayomi-Server, branch rust-port (remote `port`); extensions repo D:/Documents/Github/extensions-source, branch rust-port. Read rust/AGENTS.md, rust/HANDOFF.md and ADR-030 in rust/DECISIONS.md first, and follow their rules (ponytail smallest diff, no code comments, clippy -D warnings, never the real data dir, replay only via record-server-rust.cmd). Start with "Next" step 1 in HANDOFF.md, then step 2. Commit per step with the gates green and push both repos (server first).
