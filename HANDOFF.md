# Handoff — 2026-12-05

Load the rust-anything skill (whole-app guide) and read [AGENTS.md](AGENTS.md), [MAP.md](MAP.md), then this file.

## ⚠️ Needs the user
- **Rotate secrets** (security incident 2026-12-04 ~22:30): a bulk agent (catlib) read `~/.config/opencode/service.json` and printed environment variables, so `CLAUDE_CODE_MESSAGING_TOKEN`, `FETCHDECK_RD_TOKEN` and the opencode service password went to the omniroute provider. Since then agents run with secret env vars blanked, a safety block in every brief, and `--standalone`.
- Obligations (waive/attest/bind) stay with you; none were touched.

## Where the port stands
- Front door: [app/](app/) proxies everything; replay 553/553, fallback 100% (last report [app-cases/replay-report.md](app-cases/replay-report.md)). Fallback stays 100% until the data core switches at once (ADR-022).
- `rust/core` (`suwayomi-core`): config, db (turso schema), backup, util, graphql primitives, opds (+i18n), storage, koreader, user (settings/JWT/bcrypt), extension (store), source (extension-host Rust side), webui — 251 tests, fmt/clippy pedantic clean. Each module's left-outs are in MAP.
- Bulk agents: 7 working + 1 emergency slot ([MAP.md](MAP.md) "In progress"). Agents work in `D:/wt/suwa-<name>` (branch `wa-<name>`), I rebase, gate and fast-forward each into `rust-port`.

## In progress / broken
- See MAP "In progress". Provider (omniroute) is flaky (HTTP 502/524); agents that exit 1 are relaunched with a "resume partial work" note.
