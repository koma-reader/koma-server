# Glossary

| Term (original) | Meaning | Rust name |
| --- | --- | --- |
| Source | A catalogue that lists manga and chapters (an extension, or Local) | trait `Source` |
| Extension | An installed APK providing one or more Sources; runs in the JVM extension host | `extension` module |
| Extension host | JVM child process that loads extensions (ADR-001) | `ExtensionHost` |
| Local source | Source id 0, reads manga from the local folder | `LocalSource` |
| Manga | A series, keyed by source + url | `Manga` |
| Chapter | One chapter of a manga | `Chapter` |
| Page | One image of a chapter | `Page` |
| Category | User library grouping; id 0 is the default category | `Category` |
| Library | Manga with inLibrary = true | — |
| Meta | Free-form key/value attached to manga, chapter, category or global | `Meta` |
| Tracker | External list service (AniList, MAL, Kitsu, …) | trait `Tracker` |
| Backup / tachibk | gzip + protobuf backup compatible with Tachiyomi/Mihon | `backup` module |
| server.conf | HOCON config in the data root | `ServerConfig` |
| Data root | Directory holding server.conf, database, downloads, extensions | `data_root` |
