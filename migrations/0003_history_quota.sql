-- DP-12 F1: every stored version counts against the owner's byte quota, not only the
-- current one (08, "Limits"; A12), so history cannot grow past the quota.
CREATE OR REPLACE VIEW quotas_used AS
SELECT u.id AS user_id,
       (SELECT count(*) FROM documents d
         WHERE d.owner_id = u.id AND d.deleted_at IS NULL) AS documents,
       (SELECT coalesce(sum(v.size), 0) FROM document_versions v
          JOIN documents d ON d.id = v.document_id
         WHERE d.owner_id = u.id AND d.deleted_at IS NULL)
     + (SELECT coalesce(sum(i.size), 0) FROM images i
         WHERE i.hash IN (SELECT di.hash FROM document_images di
                            JOIN documents d ON d.id = di.document_id
                           WHERE d.owner_id = u.id AND d.deleted_at IS NULL)) AS bytes
  FROM users u;
