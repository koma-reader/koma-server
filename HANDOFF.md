# Handoff — 2026-12-05

Load the rust-anything skill (whole-app guide) and read [AGENTS.md](AGENTS.md), [MAP.md](MAP.md), then this file.

## ⚠️ Needs the user
- **Rotate secrets** (security incident 2026-12-04 ~22:30): a bulk agent (catlib) read `~/.config/opencode/service.json` and printed environment variables, so `CLAUDE_CODE_MESSAGING_TOKEN`, `FETCHDECK_RD_TOKEN` and the opencode service password went to the omniroute provider. Since then agents run with secret env vars blanked, a safety block in every brief, and `--standalone`.
- Obligations (waive/attest/bind) stay with you; none were touched.

## Where the port stands
- 2026-12-05 14:07 UTC: lifted. `rust/app` serves only Rust (no JVM, no proxy), replay 553/553, obligations clear. Left: extension install/uninstall/update via the host, WebUI setup when enabled, image conversion, EPUB/RAR local pages.
- 2026-12-05 13:20 UTC: Rust is the default (`RUST_ANYTHING_UNIT_DATACORE=original` = old proxy). Rust-only replay 553/553, fallback 0% (c008 wildcarded, ADR-026). CI green (run 47522022159). Paused before `app lift`.
- Front door: [app/](app/) proxies everything; replay 553/553, fallback 100% (last report [app-cases/replay-report.md](app-cases/replay-report.md)). Fallback stays 100% until the data core switches at once (ADR-022).
- `rust/core` (`suwayomi-core`): config, db (turso schema), backup, util, graphql primitives, opds (+i18n), storage, koreader, user (settings/JWT/bcrypt), extension (store), source (extension-host Rust side), webui — 251 tests, fmt/clippy pedantic clean. Each module's left-outs are in MAP.
- Bulk work paused 2026-12-05 at the user's request; no agents running, all work merged (see MAP "Merged 2026-12-05"). `rust/core` has 344 tests.

## In progress / broken
- Nothing in progress. Fixture dirs with binary files need a `.gitattributes` (`* -text`): a repo rule forced `eol=lf` on an extensionless PNG in the local fixtures (fixed).
- Untracked at the repo root, not created by me knowingly: `dev/`, `suwayomi/` (likely agent leftovers) and the worktree `D:/wt/suwa-webui-verify` — check before deleting.
