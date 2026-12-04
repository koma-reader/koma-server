# .tachibk backup format in Rust (prost)

Scope: ADR-004 (keep the Tachiyomi/Mihon `.tachibk` format), ADR-012 (prost). Sources fetched 2026-12-04: this repo, kotlinx.serialization `master` (repo uses 1.13.0, `gradle/libs.versions.toml:4`), prost `master`, Mihon `main`.

## 1. Container

| Fact | Source |
|---|---|
| Export: `ProtoBuf.encodeToByteArray(Backup)` then okio `gzip()` sink | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/ProtoBackupExport.kt:195-201` |
| File import: okio `gzip()` source, then decode. Not gzip means an exception (no plain-protobuf fallback) | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/ProtoBackupImport.kt:231-243`, `ProtoBackupValidator.kt:66-75` |
| Sync restore (`SyncRestoreMode.ADOPT/CONVERGE`) skips gunzip: the body is raw protobuf | `ProtoBackupImport.kt:239`, `SyncRestoreMode.kt:25-26` |
| SyncYomi upload is streamed as N encodings of `MangaChunk{1: BackupManga}` followed by `Backup` without manga; protobuf concatenation merges them into one `Backup` (repeated field 1 appends) | `server/src/main/kotlin/suwayomi/tachidesk/global/impl/sync/BackupRequestBody.kt:21-51` |
| Parser is the default `ProtoBuf` object (no custom config) | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/ProtoBackupBase.kt:13`, `server/src/main/kotlin/eu/kanade/tachiyomi/AppModule.kt:74-75` |
| Filename `org.suwayomi.tachidesk[.<name>]_yyyy-MM-dd_HH-mm.tachibk` | `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/Backup.kt:26-38` |
| Mihon import sniffs the first 2 bytes: `1f 8b` = gzip, `{}`/`{"`/`{\n` = rejected JSON, anything else = plain protobuf | https://github.com/mihonapp/mihon/blob/main/app/src/main/java/eu/kanade/tachiyomi/data/backup/BackupDecoder.kt (`read`) |

## 2. kotlinx-serialization-protobuf rules that decide the bytes

All from `https://github.com/Kotlin/kotlinx.serialization/blob/master/formats/protobuf/commonMain/src/kotlinx/serialization/protobuf/` unless noted.

1. **proto2 semantics.** "Kotlin serialization uses proto2 semantics" (docs-website/topics/serialization-protobuf.md); "Default encoding is proto2" (`ProtoBuf.kt:17`).
2. **Defaults are omitted.** `encodeDefaults` is "False by default; meaning that properties with values equal to defaults will be elided" (`ProtoBuf.kt:116-117`). The default instance is `ProtoBuf(false, ...)` (`ProtoBuf.kt:132`), and the encoder returns `proto.encodeDefaults` from `shouldEncodeElementDefault` (`internal/ProtobufEncoding.kt:25`). "Default" means the **Kotlin default in the data class**, not the proto3 zero. So `favorite = true` is omitted when true and written when false. A field with `@EncodeDefault` is always written.
3. **Nulls.** A nullable field that defaults to `null` is omitted when null (rule 2). Writing an explicit null into an optional field, a collection or a list element throws (`internal/ProtobufTaggedEncoder.kt:37-45`). So "null" on the wire is always "field absent".
4. **Missing fields on decode.** A field with a Kotlin default takes that default. A non-optional List/Map field decodes to empty, and a non-optional nullable field decodes to null (`internal/ProtobufDecoding.kt:367-379`). A non-optional scalar that is missing throws (that is why every Suwayomi model field has a default: `server/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/BackupManga.kt:9-17`).
5. **Integers.** `Int`/`Long` are varints by default (`int32`/`int64`, not zigzag) (docs "Specify integer encoding"). `Int` goes through `encodeVarint64(number.toLong())`, so a negative Int takes 10 bytes like spec `int32` (`internal/ProtobufWriter.kt:95`). `Float` = fixed32, `Double` = fixed64, `Boolean` = varint.
6. **Lists are repeated fields, unpacked unless `@ProtoPacked`** (docs "Encode numeric collections as packed fields"; `ProtobufEncoding.kt:31-44`). The repo has no `@ProtoPacked`, so `categories: List<Int>` (tag 17) is written as one tag per element. The decoder accepts both forms (same docs section).
7. **Maps** are encoded as a repeated message `{1: key, 2: value}` (`ProtobufEncoding.kt:178-179`, `MapEntryReader` in `ProtobufDecoding.kt:477-486`). Key and value are **always written**, even when empty. On decode, a map entry that has no value field is an error (entry elements are not optional, rule 4).
8. **Enums** are written as varints of the **ordinal**, unless the entries have `@ProtoNumber` (`ProtobufEncoding.kt:121-131`). An unknown number on decode throws "is not among valid ... enum proto numbers" (`ProtobufDecoding.kt:139`).
9. **Unknown fields are skipped** (`ProtobufDecoding.kt:338-339`), so Mihon-only fields are dropped on restore.
10. **ByteArray** (`bytes`): when a bytes field shows up twice, kotlinx **concatenates** the two values (`ProtobufDecoding.kt:311`). The spec and prost keep only the last value.
11. **`kotlin.time.Duration`** uses the built-in `DurationSerializer`: a STRING written as `toIsoString()` and read back with `parseIsoString` (kotlinx core `internal/BuiltInSerializers.kt:18-26`). In proto it is a `string`, not a number.
12. Order on the wire follows the order of the properties as declared. Every model here declares them in ascending tag order.

## 3. Field map (Suwayomi models; [E] = `@EncodeDefault`, always written)

`Backup` (`models/Backup.kt:10-19`): 1 backupManga[], 2 backupCategories[], 101 backupSources[], 9000 meta map<string,string>, 9001 serverSettings?, 9002 userSettings?. Tag 100 (brokenBackupSources) is reserved.

`BackupManga` (`models/BackupManga.kt:19-55`): 1 source int64 [E], 2 url [E], 3 title="", 4 artist?, 5 author?, 6 description?, 7 genre string[], 8 status int32, 9 thumbnailUrl?, 13 dateAdded int64, 14 viewer int32, 16 chapters[], 17 categories int32[] (unpacked), 18 tracking[], 100 favorite bool **default true**, 101 chapterFlags, 103 viewer_flags int32?, 104 history[], 105 updateStrategy enum default ALWAYS_UPDATE(0), 106 lastModifiedAt int64, 109 version int64, 111 initialized bool, 112 memo bytes **default `{}`** (`util/lang/JsonObject.kt:7`), 9000 meta map. Reserved: 10, 11, 12, 15, 102.

`BackupChapter` (`models/BackupChapter.kt:10-31`): 1 url [E], 2 name [E], 3 scanlator?, 4 read, 5 bookmark, 6 lastPageRead int32, 7 dateFetch int64, 8 dateUpload int64, 9 chapterNumber float, 10 sourceOrder int32, 11 lastModifiedAt int64, 12 version int64, 13 memo bytes default `{}`, 9000 meta.

`BackupCategory` (`models/BackupCategory.kt:10-22`): 1 name [E], 2 order int32, 100 flags int32, 601 version, 602 uid, 603 lastModifiedAt (int64), 9000 meta. Not read: 3.

`BackupHistory` (`models/BackupHistory.kt:9-12`): 1 url [E], 2 lastRead int64 [E].

`BackupSource` (`models/BackupSource.kt:9-14`): 1 name="", 2 sourceId int64 [E], 9000 meta.

`BackupTracking` (`models/BackupTracking.kt:9-31`): 1 syncId int32 [E], 2 libraryId int64 [E], 3 mediaIdInt int32 (deprecated), 4 trackingUrl, 5 title, 6 lastChapterRead float, 7 totalChapters int32, 8 score float, 9 status int32, 10 startedReadingDate int64, 11 finishedReadingDate int64, 12 private bool, 100 mediaId int64.

`UpdateStrategy`: ALWAYS_UPDATE=0, ONLY_FETCH_ONCE=1 (ordinal; `server/src/main/kotlin/eu/kanade/tachiyomi/source/model/UpdateStrategy.kt:9-22`).

`BackupServerSettings` (tags 1..100, 99991, 99992) and `BackupUserSettings` (tags 1..31) are **generated at build time** from the settings registry (`server/server-config-generate/.../SettingsBackupServerSettingsGenerator.kt:56-82`, `UserSettingsBackupModelGenerator.kt:56-66`). The current output is in `server/build/generated/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/BackupServerSettings.kt:31-176` and `BackupUserSettings.kt:25-57`. Every field is `T? = null`, so it is omitted when null. Types: String, Int, Boolean, Double, enum (ordinal; for example `AuthMode` NONE=0, BASIC_AUTH=1, SIMPLE_LOGIN=2, UI_LOGIN=3, `server/server-config/src/main/kotlin/suwayomi/tachidesk/graphql/types/AuthMode.kt:5-11`; `SortOrder` comes from Exposed), `Duration` (ISO string), `List<String>`, and `List<BackupSettingsDownloadConversionType>`. That last one is `{1 mimeType [required], 2 target [required], 3 compressionLevel double?, 4 callTimeout Duration?, 5 connectTimeout Duration?, 6 headers[{1 name, 2 value}]}` (`server/server-config/src/main/kotlin/suwayomi/tachidesk/manga/impl/backup/proto/models/BackupSettingsDownloadConversionType.kt:12-27`).

## 4. .proto equivalent (proto2; settings messages abbreviated)

```proto
syntax = "proto2";
package tachibk;
// "ALWAYS" = the encoder must always set Some(..) (Kotlin @EncodeDefault).
// Every other optional field: the encoder sets None when the value equals the Kotlin default.
// Fields stay optional (not required) so that proto3-style input still decodes.
message StringEntry { optional string key = 1; optional string value = 2; } // ALWAYS both
message Backup {
  repeated BackupManga    backup_manga      = 1;
  repeated BackupCategory backup_categories = 2;
  reserved 100;
  repeated BackupSource   backup_sources    = 101;
  repeated StringEntry    meta              = 9000;
  optional BackupServerSettings server_settings = 9001;
  optional BackupUserSettings   user_settings   = 9002;
}
enum UpdateStrategy { ALWAYS_UPDATE = 0; ONLY_FETCH_ONCE = 1; }
message BackupManga {
  optional int64  source = 1;            // ALWAYS
  optional string url = 2;               // ALWAYS
  optional string title = 3 [default = ""];
  optional string artist = 4;
  optional string author = 5;
  optional string description = 6;
  repeated string genre = 7;
  optional int32  status = 8;
  optional string thumbnail_url = 9;
  reserved 10, 11, 12, 15, 102;
  optional int64  date_added = 13;
  optional int32  viewer = 14;
  repeated BackupChapter  chapters = 16;
  repeated int32          categories = 17;   // proto2 default = unpacked, matches kotlinx
  repeated BackupTracking tracking = 18;
  optional bool   favorite = 100 [default = true];
  optional int32  chapter_flags = 101;
  optional int32  viewer_flags = 103;
  repeated BackupHistory history = 104;
  optional UpdateStrategy update_strategy = 105 [default = ALWAYS_UPDATE];
  optional int64  last_modified_at = 106;
  optional int64  version = 109;
  optional bool   initialized = 111;
  optional bytes  memo = 112 [default = "{}"];
  repeated StringEntry meta = 9000;
}
message BackupChapter {
  optional string url = 1; optional string name = 2;   // ALWAYS
  optional string scanlator = 3; optional bool read = 4; optional bool bookmark = 5;
  optional int32 last_page_read = 6; optional int64 date_fetch = 7; optional int64 date_upload = 8;
  optional float chapter_number = 9; optional int32 source_order = 10;
  optional int64 last_modified_at = 11; optional int64 version = 12;
  optional bytes memo = 13 [default = "{}"];
  repeated StringEntry meta = 9000;
}
message BackupCategory {
  optional string name = 1;  // ALWAYS
  optional int32 order = 2; reserved 3; optional int32 flags = 100;
  optional int64 version = 601; optional int64 uid = 602; optional int64 last_modified_at = 603;
  repeated StringEntry meta = 9000;
}
message BackupHistory { optional string url = 1; optional int64 last_read = 2; } // ALWAYS both
message BackupSource  { optional string name = 1; optional int64 source_id = 2; /*ALWAYS*/ repeated StringEntry meta = 9000; }
message BackupTracking {
  optional int32 sync_id = 1; optional int64 library_id = 2;  // ALWAYS
  optional int32 media_id_int = 3; optional string tracking_url = 4; optional string title = 5;
  optional float last_chapter_read = 6; optional int32 total_chapters = 7; optional float score = 8;
  optional int32 status = 9; optional int64 started_reading_date = 10; optional int64 finished_reading_date = 11;
  optional bool private = 12; optional int64 media_id = 100;
}
message BackupSettingsDownloadConversionHeaderType { optional string name = 1; optional string value = 2; } // ALWAYS
message BackupSettingsDownloadConversionType {
  optional string mime_type = 1; optional string target = 2;   // ALWAYS
  optional double compression_level = 3;
  optional string call_timeout = 4; optional string connect_timeout = 5;  // kotlin Duration ISO-8601
  repeated BackupSettingsDownloadConversionHeaderType headers = 6;
}
// BackupServerSettings / BackupUserSettings: one optional field per generated property,
// same tag, String->string, Int->int32, Boolean->bool, Double->double, Duration->string,
// enum->int32 (ordinal), List<String>->repeated string, List<Conv>->repeated message.
```

`StringEntry` is used instead of `map<string,string>` on purpose (trap T1). Mapping to prost: a proto2 `optional` scalar becomes `Option<T>`, `repeated` becomes `Vec<T>`, and `map` becomes `HashMap` (or `BTreeMap` with `config.btree_map(["."])`) (prost README "Field Modifiers", "Map Fields", lines 230-244, 388-393). prost decodes packed and unpacked repeated numerics alike (`prost/src/encoding.rs:224-238`).

## 5. Mihon compatibility (https://github.com/mihonapp/mihon/blob/main/app/src/main/java/eu/kanade/tachiyomi/data/backup/models/)

- **Mihon requires these fields** (no Kotlin default, so missing means decode failure): `BackupManga.source(1)`, `url(2)`; `BackupChapter.url(1)`, `name(2)`; `BackupCategory.name(1)`; `BackupSource.sourceId(2)`; `BackupTracking.syncId(1)`, `libraryId(2)`; `BackupHistory.url(1)`, `lastRead(2)`. These are exactly Suwayomi's [E] fields, and the test `server/src/test/kotlin/suwayomi/tachidesk/global/impl/sync/BackupProtoCompatTest.kt:168-200` pins them. `Backup.backupManga` has no default in Mihon either, but kotlinx decodes a missing list as empty (rule 4), so an empty library still imports.
- Type differences that are safe on the wire (all varint): Mihon `categories: List<Long>`, `BackupCategory.order/flags: Long`, `BackupChapter.lastPageRead/sourceOrder: Long`. A Suwayomi int32 decoder truncates values above 2^31.
- Mihon-only tags that Suwayomi drops on import: Backup 104 (preferences), 105 (source preferences), 106 (extension stores); BackupManga 107 favoriteModifiedAt, 108 excludedScanlators, 110 notes, 113 nextUpdate; BackupHistory 3 readDuration; BackupCategory 3 id.
- Suwayomi-only tags that Mihon ignores: 106/109 on BackupManga (Mihon marks them "artifact of the abandoned sync attempt"), chapter 11/12, category 601-603, all 9000-9002.
- Mihon reads gzip or plain protobuf. Suwayomi file import reads **gzip only**.

## Semantic traps

- **T1 prost maps drop empty keys/values.** prost's map encoder skips a key or value equal to its default (`prost/src/encoding.rs:1045-1046`). kotlinx always writes both, and **fails to decode an entry with no value** (rule 7). So a Rust export with `meta = {"k": ""}` would break import into the original server or into any kotlinx reader. Fix: `repeated StringEntry` with both fields always `Some`.
- **T2 Kotlin defaults are not proto3 zeros.** `favorite` defaults to **true** and `memo` to `{}`. A proto3-style Rust model would read a missing `favorite` as false and silently un-favorite the whole library. Use proto2 `[default = ...]` (prost getters return it) or hand-written defaults.
- **T3 Omit-if-equal-to-default.** For bytes-level parity the encoder must leave out every field that equals its Kotlin default, and must always write the [E] fields. prost writes any `Some(v)`. Writing extra zero fields is wire-compatible but not byte-equal. Compare backups after gunzip+decode, not as raw bytes.
- **T4 memo default comparison.** `memo`'s default is a ByteArray. How the generated serializer compares it with the default (reference or content) is **not verified here**. Export builds a fresh array (`handlers/BackupMangaHandler.kt:122,161`), so memo is probably always written. Settle it with a recording.
- **T5 Packed vs unpacked.** kotlinx writes `categories` (17) unpacked. A proto3 schema would make prost write it packed. Both forms decode everywhere, but the bytes differ. Use proto2.
- **T6 Enum strictness.** kotlinx throws on an unknown enum number. prost keeps a raw `i32`. To match, reject an unknown `update_strategy` and settings enums at decode. Enum numbers are **ordinals**, so their order in the Kotlin enum declarations is part of the format.
- **T7 Empty vs null lists in settings.** `List<String>? = null`: an empty list puts nothing on the wire and decodes back as **null**, not empty.
- **T8 Duration = ISO string.** `jwtTokenExpiry`, `syncInterval`, `callTimeout` and the others are strings from Kotlin's `Duration.toIsoString()`. Rust must emit and parse the same ISO-8601 subset (Kotlin uses its own formatting rules, for example hours as the largest unit). Pin the format with recorded cases.
- **T9 Repeated bytes field.** kotlinx concatenates repeated occurrences (rule 10). prost keeps the last one. This only matters for malformed or merged input, and for SyncYomi chunk concatenation, which only repeats field 1.
- **T10 Unknown fields are lost** in both kotlinx and prost (prost drops them). A Mihon backup restored then re-exported loses Mihon-only data. Same behaviour, nothing to port.
- **T11 Map order.** kotlinx writes maps in insertion order. prost `HashMap` order is random. `Vec<StringEntry>` keeps the order.
- **T12 Sync path is not gzipped** and is a concatenation of messages. The Rust decoder must merge repeated fields across concatenated input (prost `Message::merge` does), and must not gunzip sync bodies.
- **T13 Generated settings.** The tag numbers of `BackupServerSettings`/`BackupUserSettings` live in a build output that is regenerated from the settings registry. A new setting in the Kotlin tree changes the schema. Generate the Rust side from the same registry or from the generated file, never by hand.
- **T14 Gzip bytes differ.** okio uses java.util.zip. flate2 output will not be byte-identical. Compare after decompression. Whether okio's GzipSource accepts multi-member gzip was not checked, so pick flate2 `GzDecoder` (single member) unless a recording shows otherwise.

## Recommendation

1. Write a **proto2** `rust/.../tachibk.proto` like section 4 and compile it with `prost-build`. proto2 gives unpacked repeated scalars and `[default=]` getters for free. Get the authoritative schema by running kotlinx's `ProtoBufSchemaGenerator` once on `Backup.serializer().descriptor` in a JVM test (docs "Generate a ProtoBuf schema"). Diff it against the hand-written file to catch typos. It marks every field that has a Kotlin default with a "WARNING: a default value decoded when value is missing" comment.
2. Model maps as `repeated StringEntry` (T1). Put one `normalize_for_encode()` pass before encoding: set every Kotlin-default field to `None` and set [E] fields to `Some` (T3).
3. Use flate2 `GzEncoder` for files and gzip-only for file import, matching Suwayomi. Optionally accept plain protobuf like Mihon, but only as a documented change.
4. Gate equivalence by **decode-then-compare** of Kotlin-produced versus Rust-produced backups, both directions, including: a Mihon backup, a proto3/SyncYomi-style backup with zero scalars omitted (port `BackupProtoCompatTest`), `favorite=false`, `ONLY_FETCH_ONCE`, an empty meta value, settings with Durations and enums, and an empty library.
5. Derive the settings messages from `BackupServerSettings.kt`/`BackupUserSettings.kt` with a script. Do not hand-edit them (T13).
