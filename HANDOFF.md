# Handoff — 2026-12-04

Load the rust-anything skill (whole-app guide) and read [AGENTS.md](AGENTS.md), [MAP.md](MAP.md), then this file.

## Where the port stands
- Grilling done: ADR-001..022 in [DECISIONS.md](DECISIONS.md). Matter most now: ADR-001/011 (extension host), ADR-009 (turso), ADR-019 (HOCON), ADR-020 (GraphQL bar), ADR-021 (proof model), ADR-022 (data core in one piece).
- Research: all five topics in [research/](research/).
- Cases: 553 HTTP cases in [app-cases/http](app-cases/http); original replays 553/553. Route inventory: [app-cases/ROUTES.md](app-cases/ROUTES.md).
- Front door: [app/](app/) proxies everything (WebSocket via `src/tunnel.rs`); replay 553/553, fallback 100%. Last report: [app-cases/replay-report.md](app-cases/replay-report.md).
- Wave: A (not started). Next unit: `config` (hocon-parser read + own line editor, see research/hocon.md §4), built inside `rust/app` as part of the data-core block (ADR-022), not wired until the block switches.

## In progress / broken
- Nothing in progress. Obligations: run with `--lang kotlin`; 209 open, most are framework glue for the user's waiver decision later (ADR-021).
