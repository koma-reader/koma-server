BEGIN;
DROP TRIGGER update_manga_user;
DROP TRIGGER update_manga_bump_user_versions;
DROP TRIGGER insert_manga_category_update_version;
DROP TRIGGER delete_manga_category_update_version;
DROP TRIGGER trackrecord_insert_manga_version;
DROP TRIGGER trackrecord_update_manga_version;
DROP TRIGGER trackrecord_delete_manga_version;
DROP TRIGGER insert_manga_user_last_modified_at;
DROP TRIGGER insert_chapter_user_last_modified_at;
DROP TRIGGER update_chapter_user;
CREATE TABLE new_sourcemeta (
    id INTEGER PRIMARY KEY,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    source_ref INTEGER NOT NULL,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, source_ref, meta_key)
);
INSERT INTO new_sourcemeta (id, meta_key, value, source_ref, user_id)
    SELECT id, meta_key, value, source_ref, user_id FROM sourcemeta;
DROP TABLE sourcemeta;
ALTER TABLE new_sourcemeta RENAME TO sourcemeta;
CREATE INDEX idx_sourcemeta_source ON sourcemeta (source_ref);

CREATE TABLE new_globalmeta (
    id INTEGER PRIMARY KEY,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, meta_key)
);
INSERT INTO new_globalmeta (id, meta_key, value, user_id)
    SELECT id, meta_key, value, user_id FROM globalmeta;
DROP TABLE globalmeta;
ALTER TABLE new_globalmeta RENAME TO globalmeta;

CREATE TABLE new_mangauser (
    id INTEGER PRIMARY KEY,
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
INSERT INTO new_mangauser (id, manga, user_id, in_library, in_library_at, viewer, viewer_flags, chapter_flags, version, is_syncing, last_modified_at)
    SELECT id, manga, user_id, in_library, in_library_at, viewer, viewer_flags, chapter_flags, version, is_syncing, last_modified_at FROM mangauser;
DROP TABLE mangauser;
ALTER TABLE new_mangauser RENAME TO mangauser;

CREATE TABLE new_mangameta (
    id INTEGER PRIMARY KEY,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    manga_ref INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, manga_ref, meta_key)
);
INSERT INTO new_mangameta (id, meta_key, value, manga_ref, user_id)
    SELECT id, meta_key, value, manga_ref, user_id FROM mangameta;
DROP TABLE mangameta;
ALTER TABLE new_mangameta RENAME TO mangameta;
CREATE INDEX idx_mangameta_manga ON mangameta (manga_ref);

CREATE TABLE new_chapteruser (
    id INTEGER PRIMARY KEY,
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
INSERT INTO new_chapteruser (id, chapter, user_id, read, bookmark, last_page_read, last_read_at, is_downloaded, is_download_requested, version, is_syncing, last_modified_at)
    SELECT id, chapter, user_id, read, bookmark, last_page_read, last_read_at, is_downloaded, is_download_requested, version, is_syncing, last_modified_at FROM chapteruser;
DROP TABLE chapteruser;
ALTER TABLE new_chapteruser RENAME TO chapteruser;
CREATE INDEX chapteruser_user_read_chapter ON chapteruser (user_id, read, chapter);
CREATE INDEX chapteruser_user_last_read_at_chapter ON chapteruser (user_id, last_read_at DESC, chapter);
CREATE INDEX chapteruser_user_downloaded_chapter ON chapteruser (user_id, is_downloaded, chapter);
CREATE INDEX chapteruser_user_bookmarked_chapter ON chapteruser (user_id, bookmark, chapter);

CREATE TABLE new_chaptermeta (
    id INTEGER PRIMARY KEY,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    chapter_ref INTEGER NOT NULL REFERENCES chapter(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, chapter_ref, meta_key)
);
INSERT INTO new_chaptermeta (id, meta_key, value, chapter_ref, user_id)
    SELECT id, meta_key, value, chapter_ref, user_id FROM chaptermeta;
DROP TABLE chaptermeta;
ALTER TABLE new_chaptermeta RENAME TO chaptermeta;
CREATE INDEX idx_chaptermeta_chapter ON chaptermeta (chapter_ref);

CREATE TABLE new_page (
    id INTEGER PRIMARY KEY,
    "index" INTEGER NOT NULL,
    url TEXT NOT NULL,
    image_url TEXT,
    chapter INTEGER NOT NULL REFERENCES chapter(id) ON DELETE CASCADE,
    UNIQUE (chapter, "index")
);
INSERT INTO new_page (id, "index", url, image_url, chapter)
    SELECT id, "index", url, image_url, chapter FROM page;
DROP TABLE page;
ALTER TABLE new_page RENAME TO page;

CREATE TABLE new_categorymeta (
    id INTEGER PRIMARY KEY,
    meta_key TEXT NOT NULL,
    value TEXT NOT NULL,
    category_ref INTEGER DEFAULT 0 REFERENCES category(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, category_ref, meta_key)
);
INSERT INTO new_categorymeta (id, meta_key, value, category_ref, user_id)
    SELECT id, meta_key, value, category_ref, user_id FROM categorymeta;
DROP TABLE categorymeta;
ALTER TABLE new_categorymeta RENAME TO categorymeta;
CREATE INDEX idx_categorymeta_category ON categorymeta (category_ref);

CREATE TABLE new_categorymanga (
    id INTEGER PRIMARY KEY,
    category INTEGER NOT NULL REFERENCES category(id) ON DELETE CASCADE,
    manga INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES useraccount(id) ON DELETE CASCADE,
    UNIQUE (user_id, category, manga)
);
INSERT INTO new_categorymanga (id, category, manga, user_id)
    SELECT id, category, manga, user_id FROM categorymanga;
DROP TABLE categorymanga;
ALTER TABLE new_categorymanga RENAME TO categorymanga;
CREATE INDEX idx_categorymanga_category ON categorymanga (category);
CREATE INDEX idx_categorymanga_manga ON categorymanga (manga);

CREATE TRIGGER update_manga_user AFTER UPDATE ON mangauser
WHEN NOT NEW.is_syncing AND (
    OLD.in_library IS NOT NEW.in_library
    OR OLD.in_library_at IS NOT NEW.in_library_at
    OR (OLD.version IS NOT NEW.version AND NEW.last_modified_at IS NOT unixepoch())
)
BEGIN
    UPDATE mangauser SET
        version = CASE WHEN OLD.in_library IS NOT NEW.in_library OR OLD.in_library_at IS NOT NEW.in_library_at THEN NEW.version + 1 ELSE NEW.version END,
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
    UPDATE mangauser SET version = version + 1, last_modified_at = unixepoch() WHERE manga = NEW.manga AND user_id = NEW.user_id AND NOT is_syncing;
END;

CREATE TRIGGER delete_manga_category_update_version AFTER DELETE ON categorymanga
BEGIN
    UPDATE mangauser SET version = version + 1, last_modified_at = unixepoch() WHERE manga = OLD.manga AND user_id = OLD.user_id AND NOT is_syncing;
END;

CREATE TRIGGER trackrecord_insert_manga_version AFTER INSERT ON trackrecord
BEGIN
    UPDATE mangauser SET version = version + 1, last_modified_at = unixepoch() WHERE manga = NEW.manga_id AND user_id = NEW.user_id AND NOT is_syncing;
END;

CREATE TRIGGER trackrecord_update_manga_version AFTER UPDATE ON trackrecord
BEGIN
    UPDATE mangauser SET version = version + 1, last_modified_at = unixepoch() WHERE manga = NEW.manga_id AND user_id = NEW.user_id AND NOT is_syncing;
END;

CREATE TRIGGER trackrecord_delete_manga_version AFTER DELETE ON trackrecord
BEGIN
    UPDATE mangauser SET version = version + 1, last_modified_at = unixepoch() WHERE manga = OLD.manga_id AND user_id = OLD.user_id AND NOT is_syncing;
END;

CREATE TRIGGER insert_manga_user_last_modified_at AFTER INSERT ON mangauser
WHEN NOT NEW.is_syncing AND NEW.last_modified_at IS NOT unixepoch()
BEGIN
    UPDATE mangauser SET last_modified_at = unixepoch() WHERE id = NEW.id;
END;

CREATE TRIGGER insert_chapter_user_last_modified_at AFTER INSERT ON chapteruser
WHEN NOT NEW.is_syncing AND NEW.last_modified_at IS NOT unixepoch()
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

PRAGMA user_version = 2;
COMMIT;
