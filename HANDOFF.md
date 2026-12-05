# Handoff — 2026-12-05 (16:00 UTC)

Load the rust-anything skill (whole-app guide) and read [AGENTS.md](AGENTS.md), [MAP.md](MAP.md), [DECISIONS.md](DECISIONS.md) (ADR-030 is the current plan), then this file.

## ⚠️ Needs the user
- **Rotate secrets** (incident 2026-12-04): `CLAUDE_CODE_MESSAGING_TOKEN`, `FETCHDECK_RD_TOKEN`, the opencode service password.
- Waive/attest/bind obligations, edits to recorded cases (`app-cases/`), and installing toolchains are the user's calls.
- **Never run the server on the real data dir** (`%LOCALAPPDATA%\Tachidesk`). Replay only with `--build "cmd /c record-server-rust.cmd"`; manual runs pass `-Dsuwayomi.tachidesk.config.server.rootDir=<scratch>` (quoted in PowerShell). A bare-exe replay rewrote the user's server.conf twice; restored from `E:\dl\server.conf`, damaged copies in `E:\dl\damaged-2221\`.

## Where it stands
- Pure Rust server, no JVM, replay 553/553, obligations clear (ADR-027..029).
- Extensions (ADR-030, ext repo ADR-019) are separate WASM components:
  - Interface: `source-api/wit/extension.wit` (import `http.send`; export `manifest`, `call` with a JSON `Call`, `fetch-image`, `fetch-thumbnail` returning bytes). Guest glue: `source-api/src/guest.rs` (`export_extension!`), shared envelope `source-api/src/call.rs`.
  - Host: `core/src/source/wasm.rs` (wasmtime 51, WASI with no files/env/sockets, HTTP via `HostHttp`), loader `core/src/source/wasm_extensions.rs` reads `<rootDir>/extensions/*.wasm` at startup and fills the `extension`/`source` tables.
  - The server repo has no dependency on the extensions repo (path deps, `rust_ports.rs`, CI checkout removed).
- Extensions repo (`D:/Documents/Github/extensions-source`, yeetologist/suwayomi-extensions-rs, branch `rust-port`): `ext-common` takes `suwayomi-source-api` from this repo by git (branch rust-port), so push the server first, then `cargo update` there. Build: `cargo build -p hentaifox -p comix --target wasm32-wasip2 --release` → `D:/cargo-target/wasm32-wasip2/release/*.wasm`.
  - hentaifox.wasm: verified end to end (sources, popular, chapters, thumbnail and page bytes).
  - comix.wasm: loads, but the live site changed: apicore now imports `{a,b,c,x}`, `apicore_key.rs` expects `{n,r,t}` (native fails too). QuickJS inside wasm is not yet proven on a live key.
  - The 15 other crates are empty and their test files do not compile (pre-existing); ports stay paused until the store works.

## Next (ADR-030 order)
1. Fix comix key extraction for the new apicore import shape (check the Kotlin extension upstream), rebuild comix.wasm, verify a live popular page.
2. Store install: `extensionStores` index (keiyoushi format + `wasm`, `sha256`, `engine`), Ed25519-signed `index.json` + `.sig` with `sequence`, key pinned on first add; install/uninstall/update write/remove `<rootDir>/extensions/<pkg>.wasm` and reload (today these return "requires the extension host"). Reuse fetchdeck's scheme: `D:/Documents/Github/jdownloader_mirror/rust/plugins/scripts/sign.ts`, verifier in `crates/core/src/updater.rs`.
3. Extensions repo CI: build every `.wasm`, sign the index (key only as a CI secret), deploy to GitHub Pages (fetchdeck `plugins-publish.yml` pattern).
4. Move `source-api` to its own repo and the extensions repo to its own org.
5. `sites.rs` theme descriptors to JSON; then resume the 15 crates.
- Gaps: no automated test loads a real `.wasm`; a trapped extension stays broken until restart; no fuel/time limit; image conversion; EPUB/RAR local pages; H2 migration needs the jar (ADR-025).

## Prompt for a new session
> Continue the Suwayomi Rust port. Repo D:/Documents/Github/Suwayomi-Server, branch rust-port (remote `port`); extensions repo D:/Documents/Github/extensions-source, branch rust-port. Read rust/AGENTS.md, rust/HANDOFF.md and ADR-030 in rust/DECISIONS.md first, and follow their rules (ponytail smallest diff, no code comments, clippy -D warnings, never the real data dir, replay only via record-server-rust.cmd). Start with "Next" step 1 in HANDOFF.md, then step 2. Commit per step with the gates green and push both repos (server first).
