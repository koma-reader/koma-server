# Research: reading/writing server.conf (HOCON) in Rust

Topic for ADR-004 (keep server.conf + keys) and ADR-012 (stack: "hocon-rs (or a small own reader if research finds it lacking)").
Paths are relative to the repo root (D:\Documents\Github\Suwayomi-Server). Checked 2026-12-04.

## 1. How the Kotlin server uses HOCON

Libraries: com.typesafe:config 1.4.10 and config4k 0.7.0 (gradle/libs.versions.toml:97-98).

### 1.1 Loading (read path)
- ConfigManager.loadConfigs() builds one merged tree (AndroidCompat/Config/src/main/java/xyz/nulldev/ts/config/ConfigManager.kt:59-89),
  priority high to low:
  1. parseMap { "androidcompat.rootDir" = "<rootDir>/android-compat" } (:63-69)
  2. user file <rootDir>/server.conf via ConfigFactory.parseFile (:29, :51-54)
  3. classpath compat-reference.conf (:61)
  4. classpath server-reference.conf (:62)
  joined by a .withFallback(...) chain and one .resolve() (:74-81).
- It is ConfigFactory.parseFile, NOT ConfigFactory.load: no automatic JVM system-property overlay and no application.conf/reference.conf
  discovery. -D overrides are done by hand (section 1.3).
- rootDir itself comes only from -Dsuwayomi.tachidesk.config.server.rootDir, default AppDirs user data dir "Tachidesk"
  (AndroidCompat/Config/.../ApplicationRootDir.kt:12-19; docs/Configuring-Suwayomi‐Server.md:330-334).
- parseFile on a missing file returns an empty config (ConfigParseOptions.allowMissing defaults to true;
  https://github.com/lightbend/config/blob/main/config/src/main/java/com/typesafe/config/impl/Parseable.java ~L549-556).
  First boot then copies server-reference.conf to <rootDir>/server.conf byte-for-byte (server/src/main/kotlin/suwayomi/tachidesk/server/ServerSetup.kt:305-311).
- ServerConfig reads the subtree getConfig("server") (server/server-config/src/main/kotlin/suwayomi/tachidesk/server/ServerConfig.kt:70, :1231-1236);
  each property is read by config4k with the Kotlin property name as key (AndroidCompat/Config/.../ConfigModule.kt:51).

### 1.2 HOCON features actually used
| Feature | Where | Needed in Rust? |
|---|---|---|
| Comments '#' (whole-line and trailing) | every line of server-reference.conf / server.conf (e.g. data-record/server.conf:1-3) | yes |
| Root without braces, dotted path keys 'server.port = 4567' | all keys (data-record/server.conf) | yes |
| Unquoted strings (enums) 'server.authMode = NONE' | data-record/server.conf (authMode, webUIFlavor, databaseType...) | yes |
| Quoted strings, ints, doubles '23.0', booleans | throughout | yes |
| Arrays '[]', '[a, b]' | server.extensionStores (data-record/server.conf), AndroidCompat/src/main/resources/compat-reference.conf:21-24 | yes |
| Objects / nested maps, quoted keys containing '/' or '.' ('"image/webp"') | server.downloadConversions / serveConversions (server/server-config/.../util/DownloadConversionType.kt:38-60; commented example in data-record/server.conf:28-31) | yes |
| Substitutions '${a.b}', also inside arrays | ONLY in compat-reference.conf:7-27 | yes (internal file only) |
| Value concatenation (substitution + unquoted text) | compat-reference.conf:7 '${androidcompat.rootDir}/appdata' | yes |
| Fallback merge across 4 sources, then resolve after merge | ConfigManager.kt:74-81 (rootDir from layer 1 feeds compat substitutions) | yes |
| Duplicate keys / object merging | not used deliberately; possible in user-edited files | Typesafe semantics: last wins, objects merge |
| Durations as strings "5m", "60d" | jwtTokenExpiry etc., parsed by kotlin.time.Duration.parse, NOT HOCON durations (server/server-config/.../util/DurationType.kt) | no HOCON duration support needed |
| Sizes "10mb" | maxLogFileSize read as plain String (ServerConfig.kt:461) | no |
| include | none (rg over all *.conf) | no |
| '${?ENV}' / env vars | none in any .conf; no System.getenv used for config (rg) | no (see trap T6) |
| +=, multi-line strings, numeric-index objects as arrays | none found | no |

### 1.3 System-property overrides (-Dsuwayomi.tachidesk.config.server.*)
- Implemented in SystemPropertyOverrideDelegate (AndroidCompat/Config/.../ConfigModule.kt:38-75): key = "suwayomi.tachidesk.config.<module>.<property>" (:49).
  The value is parsed as HOCON 'internal=<raw>' (:57); if that throws, the raw string is used (:58-60); config4k then reads it as the property type (:62-67).
  Only the "server" module can be overridden (ServerConfig.kt:96-101; the AndroidCompat modules are plain ConfigModule).
- Read once, when the MutableStateFlow is first created; the flow is cached (server/server-config/.../settings/SettingDelegate.kt:108-113). The override never touches server.conf.
- Used by launchers/tests: record-server.cmd:5 (JAVA_TOOL_OPTIONS), scripts/resources/pkg/systemd/suwayomi-server.conf:5, server/build.gradle.kts:211-226; documented in docs/Configuring-Suwayomi‐Server.md:319-323.
- Env vars: none in this repo. (The separate Suwayomi-Server-docker repo maps env vars to config; not checked here.)

### 1.4 Writing back to server.conf
Three write paths, all text-preserving via com.typesafe.config.parser.ConfigDocument:
1. One setting changes: the GraphQL setSettings mutation sets the MutableStateFlow -> a collector (drop(1), distinctUntilChanged, filter "differs from the current config")
   -> GlobalConfigManager.updateValue("server.<name>", value) (SettingDelegate.kt:131-144).
   updateValue (ConfigManager.kt:101-121), under a Mutex: converts the Kotlin value to a ConfigValue with config4k toConfig, then
   ConfigDocumentFactory.parseFile(server.conf).withValue(path, value).render() -> writeText. It also patches the in-memory Config.
2. Startup upgrade: updateUserConfig (ConfigManager.kt:144-180, called from ServerSetup.kt:312-321). If a 2-level key of the reference
   is missing from the user file, or the user file has a key with at most 1 dot that the reference lacks, it REBUILDS the file:
   start from the server-reference.conf text, apply with withValue every user entrySet() value that exists in the reference (or has more than 1 dot),
   run migrateConfig (server/server-config/.../ConfigMigration.kt:37-81; it may withValue new keys), write.
   => user comments, user key order and unknown keys are LOST on upgrade; the reference layout and comments win.
3. resetSettings mutation: overwrites the file with the server-reference.conf text (ConfigManager.kt:128-135; server/src/main/kotlin/suwayomi/tachidesk/graphql/mutations/SettingsMutation.kt:84).

ConfigDocument semantics (lightbend/config: parser/ConfigDocument.java:23-55, impl/SimpleConfigDocument.java:32-38, impl/ConfigNodeObject.java:44-121,171-245;
https://github.com/lightbend/config/tree/main/config/src/main/java/com/typesafe/config):
- "preserving all formatting and syntax details": comments, whitespace and order are kept.
- withValue: if the path exists, removes all earlier duplicates and replaces the value at the LAST occurrence; otherwise adds it (inside an
  existing object when a prefix object exists, else at the end of the root, with matching indentation).
- withValue renders the new value with ConfigRenderOptions.defaults().setOriginComments(false), then trim(): JSON=true, formatted=true.
  So strings are written double-quoted (an enum written by the app becomes 'server.authMode = "UI_LOGIN"', while the reference has
  unquoted NONE) and objects as multi-line formatted JSON.
- A trailing '# comment' after the old value on the same line survives (it is a separate token).

The reference file itself is generated at build time (server/server-config-generate/.../SettingsConfigFileGenerator.kt:49-108): '# Group' headers,
'key = value # description', strings forced into quotes (:85-87), other values rendered with JSON=false, formatted=true and
NOT trimmed. That is why an object produces 'server.downloadConversions = {}' followed by a separate line ' # default: {} ...'
(data-record/server.conf:26-27). The Rust port should embed the generated file as a static resource, not regenerate it (ADR: server-config-generate is out of scope).

### 1.5 Other HOCON uses
- Debug log of the merged config, rendered concise+formatted (ServerSetup.kt:219-230).
- User-settings backfill file: written with render(concise().setJson(true)), read with parseFile (server/src/main/kotlin/suwayomi/tachidesk/server/user/UserSettingsBackfill.kt:69-100). It is JSON, so serde_json is enough.
- UserSettings.decode parses 'internal=<raw>' for non-primitive values (server/src/main/kotlin/suwayomi/tachidesk/server/settings/UserSettings.kt:199-203).

## 2. Rust crates

Data from the crates.io API (https://crates.io/api/v1/crates/<name>) and the repos' READMEs, 2026-12-04.

| Crate | Latest / last publish | Downloads | Status | Read features vs. list | Comment-preserving edit? |
|---|---|---|---|---|---|
| hocon (mockersf/hocon.rs) | 0.9.0 / 2022-04-25 | 266k | repo ARCHIVED; README: "don't have the time to update its dependencies ... stuck on an old version of nom" | full spec checklist (substitutions, includes, path keys, concatenation, merging) | no (load + serde only) |
| hocon_ (pepa65/hocon) | 0.12.13 / 2026-12-04 | 3k | fork of the above via maoertel/hocon.rs, 1 star | same as hocon | no |
| hocon-rs (mikai233/hocon-rs) | 0.2.0 / 2026-08-13 | 7k | README: "still under active development ... the public API may still change"; the GitHub repo returns 404 today (gh api repos/mikai233/hocon-rs) | claims full spec, serde, includes, substitutions; warns "Behavior may differ slightly from the official Java version" for substitutions | no |
| hocon-parser (o3co/rs.hocon) | 1.14.4 / 2026-11-30 | 6k | active (pushed 2026-11-30), CI + coverage, MSRV 1.82; tested against fixtures shared with its ts/go/py siblings; reports "In-scope only 100.0%" | parse_file, with_fallback, deferred resolve() (mirrors Lightbend parseString/withFallback/resolve), env fallback controllable via parse_with_env, serde get_as/deserialize | no: render_hocon() renders a RESOLVED config (data round-trip only, comments lost); README stance: "not a low-level parser API" |
| hocon-linked | 0.5.3-dev / 2021-11-01 | 2k | dead | - | no |
| config (config-rs) | 0.15.27 | 136M | active | no HOCON format | no |
| brokk-tree-sitter-hocon | 0.1.0 / 2026-11-09 | 4.6k | new | CST only (no merge/resolve) | could find byte ranges for an editor; no edit API |

Sources: https://github.com/mockersf/hocon.rs (README), https://github.com/pepa65/hocon (README), https://docs.rs/crate/hocon-rs/0.2.0/source/README.md,
https://crates.io/api/v1/crates/hocon-rs/0.2.0 (features: properties, urls_includes, json_arbitrary_precision), https://github.com/o3co/rs.hocon (README), https://docs.rs/hocon-parser/latest/hocon/.

Conclusion: every crate covers the READ side of what Suwayomi needs. None offers an equivalent of Typesafe ConfigDocument
(edit one path in the original text and keep comments and order). The write side is our own code whichever crate we pick.

## 3. Semantic traps

- T1 Write format: the JVM writes changed values JSON-quoted ('"UI_LOGIN"', '"0.0.0.0"') and objects as multi-line JSON; untouched keys keep their
  original (e.g. unquoted) form. A byte-diff test against the JVM must reproduce this, or compare parsed values only.
- T2 The last occurrence wins, and earlier duplicates are deleted on write (ConfigDocument.java:24-27). A naive "replace the first match" editor differs for files with duplicates.
- T3 Missing key on write: appended at the end of the root (or inside an existing 'server { }' block if the user wrote braces). Users may write block style; the editor must handle dotted and nested forms, or fall back (see Recommendation).
- T4 The upgrade rebuild (ConfigManager.kt:144-180) discards user comments, unknown keys and order, and only runs when the 2-level key set differs. Port the exact trigger rule (keys with more than 1 dot are kept and never count as outdated).
- T5 -D override parsing: HOCON 'internal=<raw>' first, raw string on a parse error. '-D...port=4599' is an int; '-D...webUIInterface=electron' is the unquoted string "electron" that must still map to the enum ELECTRON (config4k enum read; check its case handling before porting). Overrides are never written to the file, but a later setSettings for that key IS written.
- T6 Typesafe resolve() falls back to environment variables for unresolved substitutions by default (ConfigResolveOptions.defaults, useSystemEnvironment; https://lightbend.github.io/config/latest/api/com/typesafe/config/ConfigResolveOptions.html). hocon-parser does the same by default. This only matters if a user writes '${X}' in server.conf; keep the default.
- T7 Merge order: user values override compat-reference and server-reference; the rootDir map overrides even the user file (a user-set androidcompat.rootDir is ignored). Substitutions in compat-reference must resolve AFTER the merge.
- T8 A missing server.conf is not an error (allowMissing). An unparseable server.conf throws at startup in the JVM.
- T9 Validation: an invalid value at load logs a warning and falls back to the default in memory only (SettingDelegate.kt:115-128); the file keeps the bad value.
- T10 Durations are strings parsed by Kotlin Duration.parse ("5m", "60d", ISO "PT5M"), not HOCON durations; do not let a crate's get_duration reinterpret them. Double settings are written as '12.0', not '12'.
- T11 Strings containing '#', '//', ':' or backslashes (URLs, Windows paths like 'D:\x') must be quoted and escaped on write; Typesafe JSON-quotes every string ('"D:\\x"').
- T12 Concurrency: writes are serialized by a Mutex and re-read the file each time (ConfigManager.kt:101-121); keep the read-modify-write under one lock.
- T13 The comment line ' # default: {} ...' after object values (data-record/server.conf:26-27) is a standalone comment, not attached to the key; an editor must not move or drop it.

## 4. Recommendation

1. READ: use hocon-parser (crate hocon-parser, lib name 'hocon'). It is the only maintained crate whose API matches the Kotlin flow 1:1
   (parse each layer unresolved -> with_fallback chain -> resolve once), with env control, serde and a published conformance suite.
   Do not use 'hocon' (archived). hocon-rs is a weaker second choice: 0.x with an unstable API, the repo is currently unreachable, and it warns that its substitution semantics differ from Java.
   Update ADR-012 to say "hocon-parser" instead of "hocon-rs".
2. WRITE: write a small own line-based editor for server.conf, not a general HOCON CST. Limit it to what the app writes:
   set "server.<key>" to a value. Mirror ConfigDocument: find the LAST top-level 'server.<key>' assignment, replace only the value
   span (keep the trailing '# comment'), delete earlier duplicates, else append 'server.<key> = <value>' at the end; render values JSON-style
   (strings quoted and escaped, objects as JSON). If the file uses the 'server { ... }' block form, use the rebuild path (step 3) instead of editing blocks.
   shortcut: dotted-key-only editor; upgrade to a CST (e.g. tree-sitter-hocon) if users with block-style files report lost edits.
3. UPGRADE/RESET: port updateUserConfig as "start from the embedded server-reference.conf text, apply the user's resolved values with the same editor, run migrations, write".
   It needs no comment preservation for the user file because the JVM does not preserve it either.
4. -D overrides: accept the same 'suwayomi.tachidesk.config.server.<key>' names (parse '-D' style args and JAVA_TOOL_OPTIONS so existing launchers keep working),
   parsing each value with hocon::parse("internal=" + raw) and falling back to the raw string.
5. Record-and-diff: compare the JVM's and the port's server.conf after the same setSettings calls (T1, T2, T13), using the data-record/ fixtures.
