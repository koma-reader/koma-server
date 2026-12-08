BEGIN;
DROP TRIGGER IF EXISTS update_manga_user;
DROP TRIGGER IF EXISTS update_chapter_user;
DROP TRIGGER IF EXISTS update_category_version;

CREATE INDEX IF NOT EXISTS idx_categorymanga_user_manga_cat ON categorymanga (user_id, manga, category);
CREATE INDEX IF NOT EXISTS idx_categorymanga_cat_user ON categorymanga (category, user_id);
CREATE INDEX IF NOT EXISTS idx_categorymanga_manga_user ON categorymanga (manga, user_id);
DROP INDEX IF EXISTS idx_categorymanga_user_manga;
DROP INDEX IF EXISTS idx_categorymanga_category;
DROP INDEX IF EXISTS idx_categorymanga_manga;

ANALYZE;
PRAGMA user_version = 4;
COMMIT;
