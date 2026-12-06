# Task: FlareSolverr in HostHttp (server ADR-031)

You work alone in this git worktree. Read rust/AGENTS.md (Rust rules, gates, no comments) and ADR-031 in rust/DECISIONS.md first.

## Goal
Port the Cloudflare handling of server/src/main/kotlin/eu/kanade/tachiyomi/network/interceptor/CloudflareInterceptor.kt (CloudflareInterceptor + CFClearance; read the whole file) into rust/core/src/source/host_http.rs, so every WASM extension request that hits a Cloudflare challenge is solved through a FlareSolverr-compatible service and replayed.

## Behaviour to match (the Kotlin file is the reference)
- Detection: same status codes (ERROR_CODES) and `Server` header values (SERVER_CHECK) as the Kotlin.
- Disabled (`flareSolverrEnabled` false): error "Cloudflare bypass currently disabled" (map to the existing SourceError the host already returns for HTTP errors; keep the host name in the message).
- Enabled: POST to `<flareSolverrUrl>/v1` with the same JSON body fields as the Kotlin (cmd, url, maxTimeout from flareSolverrTimeout seconds, session/session_ttl_minutes from flareSolverrSessionName/flareSolverrSessionTtl, returnOnlyCookies = !flareSolverrAsResponseFallback). Store the solution cookies into the client's cookie store for that host and use the solution user agent for later requests to that host, then replay the original request once.
- "not detected" message: same fallback as maybeFallbackToFlareSolverResponse (return the solver's response body when flareSolverrAsResponseFallback, otherwise the original response).
- Concurrent challenges for the same host wait on one solve (Kotlin `inflightCalls`); use a tokio Mutex/OnceCell-style map, no new crate unless already in core's Cargo.toml.
- Settings are read when a challenge happens (the user can change them at runtime). Find how settings are read today (`cfg_val(config, "flareSolverrEnabled")` in rust/core/src/graphql/api_user/settings_types.rs, the defaults there) and how `HostHttp::new` is built in rust/core/src/source/wasm_extensions.rs; pass the config handle in with the smallest change.

## Tests (required)
- Unit tests in core with a local axum server on 127.0.0.1:0 acting as both the site (first request 403 + `Server: cloudflare`, then 200 only when the `cf_clearance` cookie and the solver user agent are sent) and the FlareSolverr endpoint. Cover: disabled error, solved + replayed, two concurrent requests trigger one solve, "not detected" fallback both ways.
- No test may reach the real network.

## Done means (paste raw output in the report)
From rust/core: `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings` (last lines verbatim), `cargo test` (all `test result:` lines verbatim). Same three in rust/app. Do not run `rust-anything app replay`; the orchestrator runs it.

## Never
- Edit outside rust/core/ and rust/app/ (Cargo.lock through cargo is fine). Never edit rust/app-cases/**, the Kotlin server, DECISIONS.md, AGENTS.md or lint configs. No code comments. No unwrap/expect/panic outside tests.
- Do not commit; leave changes in the working tree.

## Safety (hard rules)
- Never print, echo or inspect environment variables; never read files outside this worktree (no ~/.config, ~/.ssh, AppData). Never start the server binary. Never touch %LOCALAPPDATA%\Tachidesk.
- No network except cargo fetching crates.

## Report
Raw gate output, then: files changed, how settings reach HostHttp, anything in the Kotlin you could not reproduce.
