BEGIN;
CREATE INDEX idx_manga_source_url ON manga (source, url);
CREATE INDEX idx_mangauser_user_in_library_at ON mangauser (user_id, in_library, in_library_at DESC, manga);
CREATE INDEX idx_chapter_manga_number ON chapter (manga, chapter_number DESC, source_order DESC);
CREATE INDEX idx_categorymanga_user_manga ON categorymanga (user_id, manga);
CREATE INDEX idx_trackrecord_user_sync ON trackrecord (user_id, sync_id);
CREATE INDEX idx_usercode_created_by ON usercode (created_by);

DROP INDEX idx_chapter_manga;
DROP INDEX idx_category_id_user_id;
DROP INDEX idx_trackrecord_id_user_id;

ANALYZE;
PRAGMA user_version = 3;
COMMIT;
