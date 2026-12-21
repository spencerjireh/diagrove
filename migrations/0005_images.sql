-- 08 "Images (M3-10)": a document's image set, which decides who may read an image, is
-- every image uploaded to it and every image a retained version's text refers to. Each
-- version records the images its text refers to; each row of the set records whether
-- it came from an upload (kept for the document's life) or only from version text
-- (recomputed when versions are thinned).
ALTER TABLE document_versions ADD COLUMN images TEXT[] NOT NULL DEFAULT '{}';
ALTER TABLE document_images ADD COLUMN uploaded BOOLEAN NOT NULL DEFAULT TRUE;
