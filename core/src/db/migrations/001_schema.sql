BEGIN;
CREATE TABLE useraccount (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    password TEXT NOT NULL,
    session_version INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE userroles (
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    UNIQUE (user_id, role)
);
CREATE TABLE userpermissions (
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    permission TEXT NOT NULL,
    UNIQUE (user_id, permission)
);
CREATE TABLE usersettings (
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    UNIQUE (user_id, key)
);
CREATE TABLE usercode (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER REFERENCES useraccount(id) ON DELETE CASCADE,
    type TEXT NOT NULL,
    code_hash TEXT NOT NULL,
    created_by INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE RESTRICT,
    created_at INTEGER NOT NULL DEFAULT 0,
    expires_at INTEGER NOT NULL DEFAULT 0,
    consumed_at INTEGER,
    has_permissions INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX usercode_user_id_type_consumed_at ON usercode (user_id, type, consumed_at);
CREATE TABLE usercodepermissions (
    user_code_id INTEGER NOT NULL REFERENCES usercode(id) ON DELETE CASCADE,
    permission TEXT NOT NULL,
    UNIQUE (user_code_id, permission)
);
CREATE TABLE extensionstore (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    index_url TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    badge_label TEXT NOT NULL,
    signing_key TEXT NOT NULL,
    contact_website TEXT NOT NULL,
    contact_discord TEXT,
    is_legacy INTEGER NOT NULL DEFAULT 0,
    extension_list_url TEXT
);
CREATE TABLE extension (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    apk_name TEXT,
    icon_url TEXT NOT NULL DEFAULT 'https://raw.githubusercontent.com/tachiyomiorg/tachiyomi/64ba127e7d43b1d7e6d58a6f5c9b2bd5fe0543f7/app/src/main/res/mipmap-xxxhdpi/ic_local_source.webp',
    name TEXT NOT NULL,
    pkg_name TEXT NOT NULL UNIQUE,
    version_name TEXT NOT NULL,
    version_code INTEGER NOT NULL,
    lang TEXT NOT NULL,
    is_installed INTEGER NOT NULL DEFAULT 0,
    has_update INTEGER NOT NULL DEFAULT 0,
    is_obsolete INTEGER NOT NULL DEFAULT 0,
    class_name TEXT NOT NULL DEFAULT '',
    store_index_url TEXT,
    extension_lib TEXT NOT NULL,
    apk_url TEXT,
    content_warning INTEGER DEFAULT 0,
    jar_url TEXT DEFAULT NULL
);
CREATE INDEX extension_store_index_url ON extension (store_index_url);
CREATE TABLE source (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    lang TEXT NOT NULL,
    extension INTEGER NOT NULL REFERENCES extension(id) ON DELETE RESTRICT,
    content_warning INTEGER DEFAULT 0
);
CREATE INDEX idx_source_extension ON source (extension);
CREATE TABLE sourcemeta (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    source_ref INTEGER NOT NULL,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, source_ref, meta_key)
);
CREATE INDEX idx_sourcemeta_source ON sourcemeta (source_ref);
CREATE TABLE globalmeta (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, meta_key)
);
CREATE TABLE manga (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    url TEXT NOT NULL,
    title TEXT NOT NULL,
    initialized INTEGER NOT NULL DEFAULT 0,
    artist TEXT,
    author TEXT,
    description TEXT,
    genre TEXT,
    status INTEGER NOT NULL DEFAULT 0,
    thumbnail_url TEXT,
    source INTEGER NOT NULL,
    real_url TEXT DEFAULT NULL,
    last_fetched_at INTEGER DEFAULT 0,
    chapters_last_fetched_at INTEGER DEFAULT 0,
    thumbnail_url_last_fetched INTEGER DEFAULT 0,
    update_strategy TEXT DEFAULT 'ALWAYS_UPDATE',
    memo TEXT NOT NULL DEFAULT '{}'
);
CREATE TABLE mangauser (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    manga INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    in_library INTEGER NOT NULL DEFAULT 0,
    in_library_at INTEGER NOT NULL DEFAULT 0,
    viewer INTEGER NOT NULL DEFAULT 0,
    viewer_flags INTEGER,
    chapter_flags INTEGER NOT NULL DEFAULT 0,
    version INTEGER NOT NULL DEFAULT 0,
    is_syncing INTEGER NOT NULL DEFAULT 0,
    last_modified_at INTEGER NOT NULL DEFAULT 0,
    UNIQUE (manga, user_id)
);
CREATE TABLE mangameta (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    manga_ref INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, manga_ref, meta_key)
);
CREATE INDEX idx_mangameta_manga ON mangameta (manga_ref);
CREATE TABLE chapter (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    url TEXT NOT NULL,
    name TEXT NOT NULL,
    date_upload INTEGER NOT NULL DEFAULT 0,
    chapter_number REAL NOT NULL DEFAULT -1.0,
    scanlator TEXT,
    source_order INTEGER NOT NULL,
    manga INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    is_downloaded INTEGER DEFAULT 0,
    page_count INTEGER DEFAULT -1,
    fetched_at INTEGER DEFAULT 0,
    real_url TEXT DEFAULT NULL,
    memo TEXT NOT NULL DEFAULT '{}',
    koreader_hash TEXT,
    UNIQUE (url, manga)
);
CREATE INDEX idx_chapter_manga ON chapter (manga);
CREATE INDEX chapter_manga_source_order ON chapter (manga, source_order);
CREATE INDEX chapter_manga_fetched_at ON chapter (manga, fetched_at DESC, source_order DESC);
CREATE INDEX chapter_manga_date_upload ON chapter (manga, date_upload DESC, source_order DESC);
CREATE INDEX chapter_fetched_at ON chapter (fetched_at DESC, source_order DESC, id);
CREATE TABLE chapteruser (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    chapter INTEGER NOT NULL REFERENCES chapter(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    read INTEGER NOT NULL DEFAULT 0,
    bookmark INTEGER NOT NULL DEFAULT 0,
    last_page_read INTEGER NOT NULL DEFAULT 0,
    last_read_at INTEGER NOT NULL DEFAULT 0,
    is_downloaded INTEGER NOT NULL DEFAULT 0,
    is_download_requested INTEGER NOT NULL DEFAULT 0,
    version INTEGER NOT NULL DEFAULT 0,
    is_syncing INTEGER NOT NULL DEFAULT 0,
    last_modified_at INTEGER NOT NULL DEFAULT 0,
    UNIQUE (chapter, user_id)
);
CREATE INDEX chapteruser_user_read_chapter ON chapteruser (user_id, read, chapter);
CREATE INDEX chapteruser_user_last_read_at_chapter ON chapteruser (user_id, last_read_at DESC, chapter);
CREATE INDEX chapteruser_user_downloaded_chapter ON chapteruser (user_id, is_downloaded, chapter);
CREATE INDEX chapteruser_user_bookmarked_chapter ON chapteruser (user_id, bookmark, chapter);
CREATE TABLE chaptermeta (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    chapter_ref INTEGER NOT NULL REFERENCES chapter(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, chapter_ref, meta_key)
);
CREATE INDEX idx_chaptermeta_chapter ON chaptermeta (chapter_ref);
CREATE TABLE page (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    "index" INTEGER NOT NULL,
    url TEXT NOT NULL,
    image_url TEXT,
    chapter INTEGER NOT NULL REFERENCES chapter(id) ON DELETE CASCADE,
    UNIQUE ("index", chapter)
);
CREATE INDEX idx_page_chapter ON page (chapter);
CREATE TABLE category (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    is_default INTEGER NOT NULL DEFAULT 0,
    sort_order INTEGER NOT NULL DEFAULT 0,
    include_in_update INTEGER DEFAULT -1,
    include_in_download INTEGER DEFAULT -1,
    version INTEGER NOT NULL DEFAULT 0,
    uid INTEGER NOT NULL DEFAULT 0,
    is_syncing INTEGER NOT NULL DEFAULT 0,
    last_modified_at INTEGER NOT NULL DEFAULT 0,
    flags INTEGER NOT NULL DEFAULT 0,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    is_default_category INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_category_user_id ON category (user_id);
CREATE UNIQUE INDEX ux_category_default_per_user ON category (user_id) WHERE is_default_category;
CREATE INDEX idx_category_id_user_id ON category (id, user_id);
CREATE TABLE categorymeta (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    category_ref INTEGER DEFAULT 0 REFERENCES category(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, category_ref, meta_key)
);
CREATE INDEX idx_categorymeta_category ON categorymeta (category_ref);
CREATE TABLE categorymanga (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    category INTEGER NOT NULL REFERENCES category(id) ON DELETE CASCADE,
    manga INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, category, manga)
);
CREATE INDEX idx_categorymanga_category ON categorymanga (category);
CREATE INDEX idx_categorymanga_manga ON categorymanga (manga);
CREATE TABLE trackrecord (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    sync_id INTEGER NOT NULL,
    remote_id INTEGER NOT NULL,
    library_id INTEGER,
    title TEXT NOT NULL,
    last_chapter_read REAL NOT NULL,
    total_chapters INTEGER NOT NULL,
    status INTEGER NOT NULL,
    score REAL NOT NULL,
    remote_url TEXT NOT NULL,
    start_date INTEGER NOT NULL,
    finish_date INTEGER NOT NULL,
    private INTEGER NOT NULL DEFAULT 0,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, manga_id, sync_id)
);
CREATE INDEX idx_trackrecord_id_user_id ON trackrecord (id, user_id);
CREATE INDEX idx_trackrecord_manga ON trackrecord (manga_id);
CREATE TABLE tracksearch (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tracker_id INTEGER NOT NULL,
    remote_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    total_chapters INTEGER NOT NULL,
    tracking_url TEXT NOT NULL,
    cover_url TEXT NOT NULL,
    summary TEXT NOT NULL,
    publishing_status TEXT NOT NULL,
    publishing_type TEXT NOT NULL,
    start_date TEXT NOT NULL,
    library_id INTEGER DEFAULT NULL,
    last_chapter_read REAL NOT NULL DEFAULT 0,
    status INTEGER NOT NULL DEFAULT 0,
    score REAL NOT NULL DEFAULT 0,
    started_reading_date INTEGER NOT NULL DEFAULT 0,
    finished_reading_date INTEGER NOT NULL DEFAULT 0,
    private INTEGER NOT NULL DEFAULT 0,
    authors TEXT DEFAULT NULL,
    artists TEXT DEFAULT NULL,
    UNIQUE (tracker_id, remote_id)
);

INSERT INTO useraccount (id, username, password, session_version)
    VALUES (1, 'admin', '$2b$12$xoBumBTMLl/qMnwGLibXTeujWUltbNnHIm74BROt249GvuLJoFmiW', 0);
INSERT INTO userroles (user_id, role) VALUES (1, 'ADMIN');
INSERT INTO extension (id, apk_name, name, pkg_name, version_name, version_code, lang, is_installed, has_update, is_obsolete, class_name, store_index_url, extension_lib, apk_url, content_warning, jar_url)
    VALUES (1, 'localSource', 'Local Source fake extension', 'eu.kanade.tachiyomi.source.local', '1.2', 0, 'localsourcelang', 1, 0, 0, '', NULL, '1.2', NULL, 0, NULL);
INSERT INTO source (id, name, lang, extension, content_warning) VALUES (0, 'Local source', 'localsourcelang', 1, 0);
INSERT INTO category (id, name, is_default, sort_order, include_in_update, include_in_download, version, uid, is_syncing, last_modified_at, flags, user_id, is_default_category)
    VALUES (0, 'Default', 1, 0, -1, -1, 0, 0, 0, 0, 0, 1, 1);
UPDATE sqlite_sequence SET seq = 32 WHERE name IN ('extension', 'useraccount');

CREATE TRIGGER insert_category_uid AFTER INSERT ON category
WHEN NEW.uid = 0 OR NEW.last_modified_at = 0
BEGIN
    UPDATE category SET
        uid = CASE WHEN uid = 0 THEN 1 + abs(random() % 9223372036854775806) ELSE uid END,
        last_modified_at = CASE WHEN last_modified_at = 0 THEN unixepoch() ELSE last_modified_at END
    WHERE id = NEW.id;
END;
CREATE TRIGGER update_category_version AFTER UPDATE ON category
WHEN NOT NEW.is_syncing AND (OLD.name IS NOT NEW.name OR OLD.sort_order IS NOT NEW.sort_order)
BEGIN
    UPDATE category SET version = NEW.version + 1, last_modified_at = unixepoch() WHERE id = NEW.id;
END;
CREATE TRIGGER insert_manga_user_last_modified_at AFTER INSERT ON mangauser
WHEN NOT NEW.is_syncing
BEGIN
    UPDATE mangauser SET last_modified_at = unixepoch() WHERE id = NEW.id;
END;
CREATE TRIGGER update_manga_user AFTER UPDATE ON mangauser
WHEN NOT NEW.is_syncing AND (OLD.in_library IS NOT NEW.in_library OR OLD.in_library_at IS NOT NEW.in_library_at OR OLD.version IS NOT NEW.version)
BEGIN
    UPDATE mangauser SET
        version = CASE WHEN OLD.in_library IS NOT NEW.in_library OR OLD.in_library_at IS NOT NEW.in_library_at THEN NEW.version + 1 ELSE NEW.version END,
        last_modified_at = unixepoch()
    WHERE id = NEW.id;
END;
CREATE TRIGGER insert_chapter_user_last_modified_at AFTER INSERT ON chapteruser
WHEN NOT NEW.is_syncing
BEGIN
    UPDATE chapteruser SET last_modified_at = unixepoch() WHERE id = NEW.id;
END;
CREATE TRIGGER update_chapter_user AFTER UPDATE ON chapteruser
WHEN NOT NEW.is_syncing AND (OLD.read IS NOT NEW.read OR OLD.bookmark IS NOT NEW.bookmark OR OLD.last_page_read IS NOT NEW.last_page_read OR OLD.version IS NOT NEW.version)
BEGIN
    UPDATE chapteruser SET
        version = CASE WHEN OLD.read IS NOT NEW.read OR OLD.bookmark IS NOT NEW.bookmark OR OLD.last_page_read IS NOT NEW.last_page_read THEN NEW.version + 1 ELSE NEW.version END,
        last_modified_at = unixepoch()
    WHERE id = NEW.id;
END;
CREATE TRIGGER update_manga_bump_user_versions AFTER UPDATE ON manga
WHEN OLD.url IS NOT NEW.url OR OLD.description IS NOT NEW.description
BEGIN
    UPDATE mangauser SET version = version + 1, last_modified_at = unixepoch() WHERE manga = NEW.id AND NOT is_syncing;
END;
CREATE TRIGGER insert_manga_category_update_version AFTER INSERT ON categorymanga
BEGIN
    UPDATE mangauser SET version = version + 1 WHERE manga = NEW.manga AND user_id = NEW.user_id AND NOT is_syncing;
END;
CREATE TRIGGER delete_manga_category_update_version AFTER DELETE ON categorymanga
BEGIN
    UPDATE mangauser SET version = version + 1 WHERE manga = OLD.manga AND user_id = OLD.user_id AND NOT is_syncing;
END;
CREATE TRIGGER trackrecord_insert_manga_version AFTER INSERT ON trackrecord
BEGIN
    UPDATE mangauser SET version = version + 1 WHERE manga = NEW.manga_id AND user_id = NEW.user_id AND NOT is_syncing;
END;
CREATE TRIGGER trackrecord_update_manga_version AFTER UPDATE ON trackrecord
BEGIN
    UPDATE mangauser SET version = version + 1 WHERE manga = NEW.manga_id AND user_id = NEW.user_id AND NOT is_syncing;
END;
CREATE TRIGGER trackrecord_delete_manga_version AFTER DELETE ON trackrecord
BEGIN
    UPDATE mangauser SET version = version + 1 WHERE manga = OLD.manga_id AND user_id = OLD.user_id AND NOT is_syncing;
END;
PRAGMA user_version = 1;
COMMIT;
