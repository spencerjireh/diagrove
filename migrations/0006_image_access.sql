-- 08 "Images (M3-10)", seventh amendment: an image a version refers to joins the
-- document's set only if one of the people who made the change could read it, through
-- another document's set they can view or because they uploaded it. Each upload records
-- who made it; uploads made before this migration record no one.
ALTER TABLE document_images ADD COLUMN uploaded_by TEXT REFERENCES users (id) ON DELETE SET NULL;
