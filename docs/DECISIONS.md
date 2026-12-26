# Decisions

Source of truth for the Rust port. Numbered in order, never renumbered.

## ADR-001: Extension host sidecar
Status: accepted (2026-12-04), superseded by ADR-023
Context: Tachiyomi extensions are Android APKs (dex2jar -> JAR -> URLClassLoader) that call OkHttp, Jsoup, RxJava, Injekt, QuickJS/Duktape and WebView through AndroidCompat. A pure Rust binary cannot run them.
Decision: The Rust app owns everything except running extensions. A small JVM "extension host" keeps class loading, AndroidCompat and source calls, reached over a narrow RPC (protocol: ADR in round 2). The user will later rewrite their personal extension in Rust.
Consequences: The app is not JVM-free while JVM extensions are used. The lift keeps the extension host as a declared external component, not a fallback. AndroidCompat is not ported to Rust.

## ADR-002: HTTP server shape
Status: accepted (2026-12-04)
Context: Main.kt starts a Javalin server (REST v1, GraphQL over HTTP + WebSocket, OPDS, static WebUI). server-config-generate is a build-time tool, not a runtime entry point.
Decision: Port the server entry point only. The front door is an axum proxy in front of the original server.
Consequences: server-config-generate is out of scope.

## ADR-003: Equivalence bar
Status: accepted (2026-12-04)
Context: Clients (WebUI, Tachidesk clients) parse JSON and depend on the GraphQL schema.
Decision: REST and GraphQL JSON are equal after normalizing key order and whitespace. Status codes and GraphQL schema introspection must match exactly. Error message text and log lines are not compared.
Consequences: Cases normalize JSON; a schema introspection case is mandatory.

## ADR-004: Compatibility surface
Status: accepted (2026-12-04)
Context: Existing installs must keep working.
Decision: Keep server.conf (HOCON) and its keys, the data directory layout, REST v1 and GraphQL routes, and the Tachiyomi/Mihon .tachibk backup format.
Consequences: Needs a HOCON reader in Rust and protobuf (backup) compatibility.

## ADR-005: Database: Turso plus one-time H2 migration
Status: accepted (2026-12-04)
Context: H2 is a Java-only file format. The user chose option (a) with Turso in place of SQLite.
Decision: Use Turso (SQLite-compatible) as the database. A one-time migration tool moves existing H2 data (it needs the JVM once). Which Turso crate and whether Postgres stays: round 2.
Consequences: H2 support ends at cutover.

## ADR-006: Scope
Status: accepted (2026-12-04)
Context: The tray and KCEF are desktop/browser extras.
Decision: Keep downloads, trackers, KOReader sync, OPDS, backups and WebUI hosting. Drop the system tray. KCEF/WebView moves with the extension host (ADR-001).
Consequences: No tray icon in the Rust app.

## ADR-007: Targets
Status: accepted (2026-12-04)
Context: Users run Windows, Linux and macOS.
Decision: Windows, Linux and macOS on x86_64 and aarch64, stable Rust 1.85 or newer, one binary (plus the extension host per ADR-001).
Consequences: CI builds the six targets.

## ADR-008: Checkpoints and cutover
Status: accepted (2026-12-04)
Context: The port spans many sessions.
Decision: Stop for the user after each wave. Before the switch, run the Rust app beside the original with app shadow.
Consequences: The user decides the cutover.

## ADR-009: Turso crate
Status: accepted (2026-12-04)
Context: The user wants a pure-Rust database.
Decision: Use the `turso` crate (pure-Rust SQLite rewrite, pre-release 0.9). If research (rust/research/turso.md) finds a gap the schema needs, switch to `libsql` with a new ADR.
Consequences: Pre-release dependency; pin the exact version.

## ADR-010: Drop Postgres
Status: accepted (2026-12-04)
Context: ADR-005 chose Turso only.
Decision: Postgres support is dropped. One SQL dialect, no sqlx.
Consequences: Release notes must say so; Postgres users export a backup first. The databaseType setting stays readable but only Turso is used.

## ADR-011: Extension host RPC
Status: accepted (2026-12-04)
Context: ADR-001 keeps JVM extensions in a sidecar.
Decision: The Rust app spawns the JVM extension host as a child process and talks JSON-RPC over stdin/stdout. It covers source calls (popular, latest, search, details, chapters, pages, filters, preferences), APK install/uninstall and WebView. Rust code sees one `Source` trait; the JVM host is one implementation.
Consequences: A Rust-native source (the user's personal extension) plugs into the same trait later without the JVM.

## ADR-012: Rust stack
Status: accepted (2026-12-04)
Context: Choices for the server.
Decision: tokio, axum, async-graphql (both graphql-ws and graphql-transport-ws), reqwest, prost for backups, hocon-rs (or a small own reader if research finds it lacking).
Consequences: Research files per crate in rust/research/.

## ADR-013: Bulk port agent
Status: accepted (2026-12-04)
Context: The user provides opencode with model omniroute/deepseek-v4, variant high (about Haiku level).
Decision: Mechanical unit ports (port.rs until diff passes) go to that agent, at most 4 at once. Claude reviews and gates every result, and turns each agent mistake into a rule (rust-anything rules --add).
Consequences: Gate is never delegated.

## ADR-014: Git workflow
Status: accepted (2026-12-04)
Context: gh is set up.
Decision: Work on branch rust-port; commit each unit when its gate passes; open a draft PR with gh at each wave checkpoint. Nothing is pushed before the first checkpoint.
Consequences: Commits stay local until checkpoint 1.

## ADR-015: Obligation ledger language is Kotlin
Status: accepted (2026-12-04)
Context: Language detection reads the repo as Java (769 obligations, mostly AndroidCompat kept on the JVM by ADR-001); the port source is Kotlin (209).
Decision: Run every `rust-anything obligations` (and anything that reads the ledger) with `--lang kotlin`. The 21 AndroidCompat exports in the Kotlin ledger are shown to the user item by item before the lift; waiving is the user's decision.
Consequences: The Java AndroidCompat ledger is out of the port (ADR-001).

## ADR-016: Route coverage by hand inventory
Status: accepted (2026-12-04)
Context: The ledger detects 0 routes (Javalin DSL not recognized).
Decision: List every REST, OPDS and GraphQL operation by hand from the code in rust/app-cases/ROUTES.md and record at least one case per entry. Attesting the route family complete is the user's decision.
Consequences: ROUTES.md must be kept current with the original.

## ADR-017: Recording fixtures
Status: accepted (2026-12-04)
Context: Live sites through extensions change between runs.
Decision: Record against fixed data: generated CBZ/folder manga in the Local source and a local extension repo index served from a file. Extension behavior is covered by extension host contract tests, not app cases.
Consequences: Fixtures live in rust/app-cases/fixtures and are copied into the fresh data dir.

## ADR-018: Wave plan
Status: accepted (2026-12-04)
Context: rust/MAP.md lists units in waves A–E.
Decision: Approved as written; start Wave A (config, db-schema, leaf utilities) and the axum front door.
Consequences: Changes to the plan go to MAP.md and, if they change a decision, a new ADR.

## ADR-019: HOCON: hocon-parser plus own line editor
Status: accepted (2026-12-04)  (supersedes ADR-012 (HOCON part))
Context: rust/research/hocon.md: hocon-rs is unreliable (0.2, repo 404); no crate edits server.conf in place keeping comments and order.
Decision: Read with `hocon-parser`; write single-setting changes with our own line editor for `server.<key>` lines following ConfigDocument rules; port the startup rebuild as is.
Consequences: Replaces the HOCON part of ADR-012. Block-style `server { }` files fall back to the rebuild path, as the original does.

## ADR-020: GraphQL bar and crate version
Status: accepted (2026-12-04)  (supersedes ADR-003 (schema part))
Context: rust/research/async-graphql.md: built-in scalars, directives and introspection meta-types of async-graphql cannot match graphql-java without patching the crate.
Decision: Use async-graphql 7.2.1 (stable). Our own types, fields, arguments, enums, descriptions and deprecations must match the original's introspection exactly; built-in scalars, built-in directives and introspection meta-types may differ. Write our own graphql-transport-ws handler; reference introspection is recorded from v2.4.2512.
Consequences: The introspection case normalizes the built-in parts only.

## ADR-021: Proof model
Status: accepted (2026-12-04)
Context: Only top-level Kotlin functions bridge; Kotlin object/class members do not. Most of the 185 Kotlin export obligations are framework glue (Koin, Exposed, Javalin DSL, coroutines) with no Rust counterpart.
Decision: Routes and API answers are proven by app replay of the HTTP cases. Pure functions get unit crates with recorded cases and gate. Framework-glue exports are listed for the user's per-item waiver decision before the lift.
Consequences: Many waivers will be the user's to decide at the end; the agent never waives.

## ADR-022: The data core moves in one piece
Status: accepted (2026-12-04)
Context: During the strangler phase Rust routes and the original cannot both own server.conf, the H2 database (single writer), the download queue and the updater.
Decision: Config, database and every route that touches them are built as one block (Waves B–E). The front door keeps proxying everything until the block passes all cases, then switches it in one step behind one kill switch. Units inside the block are still claimed and tested one by one.
Consequences: Fallback rate stays 100% until the switch, then drops in one step.

## ADR-023: No JVM at all; the extension host is a bridge
Status: accepted (2026-12-05), supersedes ADR-001
Context: The user's goal is no javaw running. Extensions are Kotlin APKs; a pure Rust server cannot load them.
Decision: Extensions are rewritten in Rust (repo yeetologist/suwayomi-extensions-rs, branch rust-port, work in its rust/). The JVM extension host stays only as a bridge for extensions without a Rust port. When a Rust port exists for an installed source, the server uses it instead of the JVM one; `RUST_ANYTHING_UNIT_<NAME>=original` sends it back to the JVM.
Consequences: No AndroidCompat or WebView in Rust. Sources needing a browser fail with a clear error (extensions ADR-006). First ports: Comix, HentaiFox.

## ADR-024: Rust extensions compile into the server through a source-api crate
Status: accepted (2026-12-05)
Context: Rust extensions need the `Source` trait (rust/core/src/source/mod.rs) without depending on all of suwayomi-core.
Decision: Move the `Source` trait and its types into `rust/source-api` (crate `suwayomi-source-api`); suwayomi-core re-exports them. The extensions repo depends on it through git. Extensions are linked statically into the server; no runtime plugin ABI yet.
Consequences: Adding an extension means rebuilding the server. A plugin system (C ABI or WASM) is a later ADR.

## ADR-025: H2 migration may call java once
Status: accepted (2026-12-05)
Context: Reading an old H2 database needs the H2 jar.
Decision: h2migrate may run `java` once, only when an H2 database is found. Normal running starts no JVM.
Consequences: Users still on H2 need Java for one upgrade.

## ADR-026: Recording artifacts in replay cases
Status: accepted (2026-12-05)
Context: 13 Rust-only replay mismatches came from how the original was recorded, not from the port.
Decision: The host in Jetty error pages is not part of the contract (`c024`, `c026`, `c183`, `trap-025`, `trap-027`, `trap-184`, `trap-274`, `trap-276`: `http://[::1]:[..]` became `http://[..]`). H2 error text is not part of the contract (`c036`, `c089`, `c093`, `c099`: the message became `[..]`; status, shape, locations and path stay exact). `c008` is proven by `introspection_parity_tests.rs` (type system signature equal to the recording, Kotlin directives registered); field order and async-graphql's built-in introspection descriptions differ and the case body may be wildcarded. `c207`: tied timestamps come back in either order from the original; the Rust id order is the contract, the case stays as recorded.
Consequences: Those parts of the 12 edited cases are no longer checked by replay.

## ADR-027: Waive 769 obligations
Status: accepted (2026-12-05)
Context: no recorded case exercises 769 obligations: `error:AndroidCompat/src/main/java/android/content/ComponentName.java#createRelative:throw new IllegalArgumentException("class name cannot be emp`, `error:AndroidCompat/src/main/java/android/content/Intent.java#parseUri:throw new URISyntaxException(uri, "illegal Intent URI format`, `error:AndroidCompat/src/main/java/android/content/Intent.java#parseUri:throw new URISyntaxException(uri, "unknown EXTRA type", i);`, `error:AndroidCompat/src/main/java/android/content/Intent.java#parseUri:throw new URISyntaxException(uri, e.getMessage());`, `error:AndroidCompat/src/main/java/android/content/Intent.java#parseUri:throw new URISyntaxException(uri, e.getMessage());~2`, `error:AndroidCompat/src/main/java/android/content/res/CompatibilityInfo.java#computeCompatibleScaling:throw new RuntimeException("Stub!");`, `error:AndroidCompat/src/main/java/android/content/res/Configuration.java#generateDelta:throw new RuntimeException("Stub!");`, `error:AndroidCompat/src/main/java/android/content/res/Configuration.java#needNewResources:throw new RuntimeException("Stub!");`, `error:AndroidCompat/src/main/java/android/content/res/Resources.java#getAttributeSetSourceResId:throw new RuntimeException("Stub!");`, `error:AndroidCompat/src/main/java/android/content/res/Resources.java#registerResourcePaths:throw new RuntimeException("Stub!");` and 759 more, listed in rust/obligations-decisions.toml
Decision: waived, because ADR-001: AndroidCompat is not ported
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-028: Attest 6 families: export, command, flag, route, env, error-path
Status: accepted (2026-12-05)
Context: the ledger cannot prove these families complete (`export`: partial, 582 listed, 3 not listed; `command`: unknown, 0 listed, 3 not listed; `flag`: unknown, 0 listed, 3 not listed; `route`: unknown, 0 listed, 3 not listed; `env`: unknown, 0 listed, 3 not listed; `error-path`: partial, 187 listed, 3 not listed)
Decision: attested by a person, because Kotlin surface covered by 553 replay cases and ROUTES.md (ADR-016); Java scanner cannot list Kotlin
Consequences: `app lift` accepts the family as it is listed today; the attestation stops holding as soon as the ledger of the family changes, and a new one is then needed

## ADR-029: Waive 1 obligation
Status: accepted (2026-12-05)
Context: no recorded case exercises 1 obligation: `wildcard:http:c008-graphql-introspection#body@713695a6838fb649`
Decision: waived, because ADR-026: introspection proven by introspection_parity_tests.rs
Consequences: `app lift` no longer stops on them, and nothing proves the lifted program reproduces them; delete the entry from the decisions file to make them block again

## ADR-030: Extensions are separate, sandboxed WASM packages
Status: accepted (2026-12-05)
Context: Old Tachiyomi was taken down for serving both the reader and the extensions. The server must work with no extensions and no JVM.
Decision:
- Separation: the server ships no scrapers and no store URL, and the server repo has no dependency on the extensions repo (`rust_ports.rs`, the path deps and the CI checkout go). The extensions repo moves to its own GitHub organization; `source-api` moves to its own repo.
- Loading: extensions are WASM components run by `wasmtime` in the server, with a WIT interface generated from `source-api`. Network goes through a host import (the server's client); no file or env access; `fetch_page`/`fetch_thumbnail` return bytes.
- Delivery: stores are added by URL (`extensionStores`), none by default. The index keeps the keiyoushi format plus `wasm`, `sha256` and `engine`. One package per extension; theme sites are JSON descriptors over shared engines (`sites.rs` becomes JSON), sites that need code ship a small `.wasm` (comix keeps rquickjs inside its own `.wasm` if the test build works).
- Signing and hosting (fetchdeck pattern): CI builds every package and signs `index.json` with Ed25519 (`index.json.sig`, with a `sequence` against rollback); the key exists only as a CI secret. The site deploys to GitHub Pages. The server pins the store key on first add.
- Compatibility: source IDs stay as Kotlin computes them. An opt-in JVM bridge loads APKs; a `.wasm` with the same `pkgName` from a signed store that covers every source ID of the APK replaces it automatically (`server.extensionPreferWasm`, default true; otherwise it is offered as an update) and keeps the library.
- Order: change `source-api` (bytes, network host import, WIT), then hentaifox as the first `.wasm` loaded by the server; other ports wait for that pilot.
- Store format (2026-12-06): the signed `index.json` is the store-v2 object the server already reads (`name`, `badgeLabel`, `signingKey`, `contact`, embedded `extensionList`) plus `sequence`; each extension adds `wasm` (URL relative to the index), `sha256` (hex) and `engine` (WIT major, 1). `signingKey` is the base64 Ed25519 public key, `index.json.sig` the base64 signature of the exact bytes. Pins (key, last sequence) live in `<rootDir>/extensions/stores.json`, not the DB, so the Kotlin-compatible `extensionstore` row can keep refreshing. A store without a valid `.sig` stays listable but its extensions cannot be installed.
- Theme engines (2026-12-06): the WIT exports `configure(descriptor)`, called before `manifest` (empty for standalone extensions; `export_extension!` ignores it, `export_engine!` builds its sources from it). A store entry with a `descriptor` installs its engine once as `<rootDir>/extensions/engines/<sha256>.wasm` and the site as `<pkg>.json` (`{engine, descriptor}`); the descriptor is `{package: {pkg, name, lang, versionCode, contentWarning}, sites: [{id, name, lang, baseUrl, ...engine fields, quirks}]}`. Site-specific Kotlin code becomes named quirks in the engine, never code in the site. Pins moved to `.pins.json`.
Consequences: Extensions cannot touch the user's files or secrets. A lost or leaked signing key means users re-pin the store. Pages limits: 1 GB site, about 100 GB/month bandwidth; switch to keiyoushi's `repo`-branch pattern only if full rebuilds get slow.

## ADR-031: Anti-bot challenges
Status: accepted (2026-12-06)
Context: Extensions now run as WASM and send every request through the server's `HostHttp`. The Kotlin server solves Cloudflare with an external FlareSolverr service (`CloudflareInterceptor.kt`); the `flareSolverr*` settings are already ported but unused. Turnstile and site-specific shields (Sucuri, WebShield, Imunify360, DDoS-Guard) also block sites.
Decision:
- Cloudflare is handled in `HostHttp` for every extension, as in `CloudflareInterceptor.kt`: on 403/503 with a Cloudflare `Server` header, call the configured FlareSolverr-compatible service (`flareSolverrEnabled`, `Url`, `Timeout`, `SessionName`, `SessionTtl`, `AsResponseFallback`, read at the time of the challenge), keep the `cf_clearance` cookies and user agent per host, replay the request, and let concurrent challenges for one host share a single solve. Disabled or failed: a clear error naming the host. Byparr works through the same settings.
- No paid captcha services. ADR-041 supersedes the restriction on browsers and the static-only WebView page.
- Site-specific JS shields are solved inside the extension with `ext-common` helpers (pure Rust, or rquickjs), written only when a real site needs one (extensions ADR-020).
Consequences: Turnstile-only sites work only when the user's solver handles them. Extensions need no Cloudflare code.

## ADR-032: HTTP caching headers are outside the replay contract
Status: accepted (2026-12-06)
Context: After the cutover (lift 2026-12-05) the Rust server compresses text responses and sends ETag/304 and Cache-Control on WebUI files and thumbnails. The Kotlin recordings have none of these headers.
Decision: `cache-control`, `etag` and `vary` (presence and value) are not part of the contract: every case lists them in `optional_headers`, and c247's recorded `vary = "Origin"` is removed (Rust sends `Origin, accept-encoding`; CORS behaviour is unchanged). Body, status and every other header stay exact. ETag/304 only on WebUI static files and thumbnails, never on API responses; images are never compressed (test `image_response_is_not_compressed_with_accept_encoding_gzip`). Thumbnail prefetch is rejected (extra load on source sites).
Consequences: replay no longer checks those three headers; the last replay, before the c247 edit, was 553/554 with c247 the only difference.

## ADR-033: Speed over upstream parity of internals
Status: accepted (2026-12-08)
Context: The port is now its own project. `OPTIMIZATIONS*.md` list 82 changes, some of which change schema, public Rust types or the WIT contract.
Decision: Internals, schema, public Rust types and the extension contract may change when it makes the server faster or fixes a concurrency bug. 554/554 `app replay` stays the contract; a change that would need a recorded case edited goes to the user. Work runs as units in `PERF-PLAN.md`.
Consequences: The Kotlin code stops being the reference for internals; it stays the reference for HTTP/GraphQL behaviour.

## ADR-034: Schema migrations are an ordered `user_version` list
Status: accepted (2026-12-08)
Context: `db::open` applies `schema.sql` only when `user_version = 0`. No migration crate works with turso's async API without C SQLite (sqlx, rusqlite_migration) or an own adapter (refinery).
Decision: `core/src/db/migrations/NNN_*.sql` loaded with `include_str!`, item 0 is `schema.sql`. Each file runs in its own `BEGIN … PRAGMA user_version = N; COMMIT`. `open` runs files above the stored version; a stored version above the list is an error.
Consequences: Startup costs one PRAGMA read. Every schema change is a new file; `schema.sql` is never edited again.

## ADR-035: One writer, a read pool, `TxGuard`; turso stays at pre.8
Status: accepted (2026-12-08)
Context: `Updater` and `DownloadQueue` share one connection across workers, and the 7 transaction helpers have no rollback on drop (CONC #1).
Decision: Stay on `turso =0.9.0-pre.8`. Writes go through one writer task; reads use a small pool of connections; every transaction helper uses a guard that rolls back when dropped uncommitted. MVCC/`BEGIN CONCURRENT` waits for a newer turso.
Consequences: Writers queue instead of hitting `SQLITE_BUSY`.

## ADR-036: WIT v2 typed records next to v1
Status: accepted (2026-12-08)
Context: Every extension call passes JSON strings through `call` (OPT #30); ~631 extension crates implement v1.
Decision: Add a typed `source-v2` interface (`engine` 2). The host loads both; v1 components keep working. Moving extensions to v2 is a separate run.
Consequences: The host carries two call paths until the extensions move.

## ADR-037: Crates for the performance run
Status: accepted (2026-12-08)
Decision: Allowed: `tokio-util`, `tempfile`, `arc-swap`, `fast_image_resize` (safe API). `dashmap`, `parking_lot`, `rayon`, `governor` only after a unit shows tokio/std cannot do the job, then by ADR. The app keeps the system allocator (`mimalloc` is C).

## ADR-038: One Cargo workspace, core split into crates
Status: accepted (2026-12-08)
Decision: `rust/Cargo.toml` is the workspace with a release profile and shared `[workspace.dependencies]`/`[workspace.lints]`. `suwayomi-core` splits into crates along `graphql`, `track`, `opds` and the source host (OPT #23); `wasmtime` features are trimmed (OPT #4). Done first and alone, so the other units start on the new layout.

## ADR-039: Compact public domain structs in the server, not in source-api
Status: accepted (2026-12-08)
Decision: DEEP #27 applies to server-side structs (`Chapter`, `MangaData`, `MangaRow`, library `Manga`): `memo` and rarely-set large fields are boxed, repeated strings become `Box<str>`/`Arc<str>`. `source-api` types (`SManga`, `SChapter`) stay as they are, since the extensions repo builds against them. No `compact_str`/`smallvec` (ADR-037). Serialized output must not change.

## ADR-040: Opt-in APK bridge for keiyoushi-style stores
Status: accepted (2026-12-10), narrows ADR-023, fills in ADR-030 "opt-in JVM bridge"
Context: Users want to use Tachiyomi APK stores (keiyoushi `index.pb`) next to WASM stores. koma stays a reader: it ships no scraper and no Kotlin.
Decision:
- Stores: an `index.pb` URL is read through its sibling `index.json` (store-v2); `index.min.json` is a stub on keiyoushi.
- Host: the Kotlin extension host (`Host.kt`, `Rpc.kt`, `Wire.kt`, `HttpTape.kt`, `Main.kt`) lives in `wasm-sources/extensions` under `host/`; its CI releases `extension-host.jar`. Classpath is the official Suwayomi-Server release jar.
- Runtime: on the first APK install koma downloads Temurin JRE 21 (Adoptium API, checksum verified), the pinned Suwayomi jar and the pinned host jar (SHA-256 in koma's source) into `<rootDir>/bin/`. `server.extensionHostJava` skips the JRE download. No prompt; failures surface as the install mutation's error.
- Lifecycle: no JVM at boot; the host starts on the first APK source call and stops after `server.extensionHostIdleMinutes` (default 10) idle.
- A `.wasm` with the same `pkgName` still replaces the APK (ADR-030). The APK bridge does not provide WebView (-32004).
- Docker and Nix ship no JRE.
Consequences: README "no JVM required" stays true unless an APK is installed. Done when, on a scratch rootDir: keiyoushi `index.pb` lists, MangaDex (EN) installs and reads a chapter, no java runs before the install, and the JVM exits after the idle timeout.

## ADR-041: Shared Chromium WebView over CDP
Status: accepted (2026-12-26), supersedes the browser restriction in ADR-031.

The pure-Rust Chrome DevTools Protocol driver uses the live `server.kcefEnabled` setting. The reference configuration enables it. Browser use is opt-in per session. The first request launches an installed Chromium browser with a dedicated `cache/webview` profile or connects to an isolated context at `KOMA_WEBVIEW_CDP_URL`. Local Chromium shuts down after the last tab goes idle.

Only the `extension-v4` WIT world imports the WebView capability. It keeps the v3 source exports. Authenticated clients can also use `WS /api/v1/webview` for input, navigation and JPEG frames. Ordinary GET serves the existing localized page. Both paths share one `HostHttp` with WASM requests and synchronize cookies and per-host user agents through `settings/cookies.json`. The SSRF guard restricts navigation and intercepted requests to HTTP(S) and rejects private network destinations by default. `clearCookiesAndCache` clears browser state, the HTTP cookie store and the cache.

The interactive profile is for one trusted user. All authorized clients and installed WebView extensions share its logins. A guest can read cookies for the current page or an explicit guard-approved URL, including HttpOnly cookies. Install only trusted extensions. Reverse proxies must replace client-supplied `X-Forwarded-Host` with the public authority.

Navigation and intercepted requests validate DNS before Chromium proceeds. A blocked peer reported by CDP aborts the tab and suppresses results, but the connection may already have reached its destination. Enforce outbound network restrictions on the browser host or dedicated CDP sidecar to prevent private network contact, including DNS rebinding. Chromium runs sandboxed by default. Local root execution requires explicit `KOMA_WEBVIEW_NO_SANDBOX=1`, which removes that protection.

## ADR-042: Use mimalloc by default in the server binary
Status: accepted (2026-12-26), supersedes only the allocator clause of ADR-037.

On Linux, glibc arenas can retain memory after bursts of Cranelift compilation, keeping the server's resident memory high after compilation ends. The server binary in `app/` selects `mimalloc` as its global allocator through a default-on Cargo feature. Build with `--no-default-features` to use the system allocator. Library crates leave allocator selection to the binary, and Turso's default features remain disabled.

The same feature covers x64 and ARM64 on Linux, macOS and Windows MSVC. `libmimalloc-sys` builds the bundled native code with the `cc` crate, which is already in `Cargo.lock` for `ring`. This requires no CMake installation.

The binary enables `no_thp` to suppress mimalloc's requests for transparent huge pages. On Linux, an `always` kernel policy can still promote anonymous mappings. Mimalloc initializes its OS support before Rust enters `main`, so the binary also requests `PR_SET_THP_DISABLE` at startup unless the operator enables `MIMALLOC_ALLOW_THP`. This best-effort process setting is inherited by child processes and leaves the host policy unchanged.

Before starting Tokio, the binary sets a 200 ms purge delay with `mi_option_set_default` so `MIMALLOC_PURGE_DELAY` takes precedence. Immediate purging and a 10 ms delay raised restore CPU time in Linux trials. The 200 ms delay allows reuse during a burst while reducing peak memory during restore and cold WASM compilation. After each 60-second source eviction sweep, core invokes a callback supplied by the binary. With mimalloc, `mi_collect(true)` collects the calling thread's heap and visits the shared arenas to purge queued free ranges. It cannot collect pages still owned by other threads. A live cross-thread test confirmed that a collector can release ranges queued by a parked worker. The system allocator build uses the existing sweep without allocator work.

Only the binary changes `unsafe_code` to `deny`, with a local exception in the feature-gated `app/src/allocator.rs`. The five libraries retain `forbid`. The Rust bindings omit the two option constants. Recheck `mi_option_purge_delay` (15) and `mi_option_allow_thp` (43) against `c_src/mimalloc/v3/include/mimalloc.h` when updating the pinned `libmimalloc-sys` 0.1.49.
