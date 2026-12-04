# Suwayomi-Server → Rust: port map

Goal: a Rust app (axum) that replaces the Kotlin server; JVM kept only as the extension host (ADR-001, ADR-011). Original stays as reference.
Branch: `rust-port` (ADR-014). Measured state: `rust/PORT_MAP.md` (`rust-anything map --write`). Handoff: `rust/HANDOFF.md`.

## Decisions (rust/DECISIONS.md)
- ADR-001 extension host sidecar · ADR-002 HTTP server shape · ADR-003 equivalence bar · ADR-004 compatibility surface
- ADR-005 Turso + H2 migration · ADR-006 scope (no tray) · ADR-007 targets · ADR-008 checkpoints/shadow
- ADR-009 turso crate · ADR-010 drop Postgres · ADR-011 extension host RPC · ADR-012 Rust stack · ADR-013 bulk agent · ADR-014 git
- ADR-015 ledger is Kotlin · ADR-016 route inventory · ADR-017 fixtures · ADR-018 wave plan · ADR-019 HOCON · ADR-020 GraphQL bar
- ADR-021 proof model · ADR-022 data core in one piece

## Research (rust/research/)
turso · async-graphql · hocon · tachibk-backup · extension-host — done 2026-12-04

## Units
Grouped by feature from `analyze --whole-app --lang kotlin` (wave 5 is one tangled core; split by route slice so the front door can wire each).
States: open · claimed by <session> <date> · done (gate, replay).

### Wave A — leaves and foundations
| Unit | Source | State |
| --- | --- | --- |
| config | AndroidCompat/Config, server/server-config (settings, ServerConfig) → `rust/core/src/config` | done 2026-12-04 (14 tests incl. 2 byte-for-byte JVM fixtures; clippy pedantic clean; not wired, ADR-022). Known limits: a `server { }` block-style file is not edited (set returns an error, JVM edits it); on upgrade, keys nested deeper than `server.<key>` are written back as one object |
| util-chapter-lang-storage | eu/kanade/tachiyomi/util/{chapter,lang,storage}, manga/impl/util/{lang,storage} | open |
| i18n | suwayomi/tachidesk/i18n | open |
| db-schema | server/database (+trigger, migration), manga/model/table, global/model/table → `rust/core/src/db` | done 2026-12-04 (final H2 schema `research/h2-final-schema.sql` as one turso DDL + seeds, `PRAGMA user_version = 1`; H2 BEFORE triggers as AFTER triggers; generated `default_user_id` as a partial unique index; 8 turso tests: seeds and identity restart at 33, CASCADE, triggers, SAVEPOINT, every upsert target). Known limits: varchar lengths not enforced (research/turso.md trap 8); the H2 MIGRATIONS table is dropped |
| graphql-primitives | graphql/server/primitives, graphql/directives | open |
| backup-proto-models | manga/impl/backup/proto/models (+server-config models) | open |
| opds-model | opds/{constants,model,dto,util} | open |

### Wave B — data core
| Unit | Source | State |
| --- | --- | --- |
| front-door | rust/app (axum proxy, WebSocket tunnel) | done 2026-12-04 (replay 553/553, fallback 100%) |
| settings-user | server/settings, server/user, global/controller, global/impl (meta, settings, about) | open |
| category-manga-chapter-read | manga/model/dataclass, manga/impl (Category, Manga, Chapter, Library reads), manga/controller | open |
| extension-host | JVM host + Rust Source trait (ADR-011) | open |
| local-source | eu/kanade/tachiyomi/source/local/** | open |

### Wave C — sources and content
| Unit | Source | State |
| --- | --- | --- |
| extension-mgmt | manga/impl/extension (+github) | open |
| source-browse | manga/impl/util/source, eu/kanade/tachiyomi/source (via host) | open |
| image-cache-thumbnails | manga/impl (Page, thumbnails), util/network | open |
| downloads | manga/impl/download/** | open |
| library-update | manga/impl/update | open |

### Wave D — features
| Unit | Source | State |
| --- | --- | --- |
| backup | manga/impl/backup/proto/** | open |
| trackers | manga/impl/track/** (anilist, bangumi, kitsu, mangabaka, mangaupdates, myanimelist, shikimori) | open |
| sync | global/impl/sync, manga/impl/sync (KOReader) | open |
| opds | opds/{controller,impl,repository} | open |

### Wave E — API completion and cutover
| Unit | Source | State |
| --- | --- | --- |
| graphql-api | graphql/{queries,mutations,subscriptions,types,dataLoaders,server} | open |
| webui-server-util | server/util (WebUI download/serve), server/ (Javalin setup) | open |
| h2-migration | one-time H2 → Turso tool (ADR-005) | open |

## Open questions
- none

## Out of scope
server-config-generate (ADR-002), system tray (ADR-006), Postgres (ADR-010), porting AndroidCompat or extension code to Rust (ADR-001).
