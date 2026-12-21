//! Version history (08 "Version history"): listing and naming versions, the per-document
//! cap, and the retention thinning of A12. A removed version's authors are merged into
//! the next retained version.

use crate::{Result, Store, Time};
use serde_json::{json, Value};
use sqlx::postgres::PgConnection;
use sqlx::FromRow;
use std::collections::{BTreeMap, HashMap};

/// A version as the history routes show it, before author names are filled in.
#[derive(Debug, Clone, FromRow)]
pub struct VersionInfo {
    pub version: i64,
    pub kind: String,
    pub name: Option<String>,
    pub restored_from: Option<i64>,
    pub created_at: Time,
    pub size: i64,
    pub authors: Value,
    pub author_id: Option<String>,
    pub token_id: Option<String>,
}

impl VersionInfo {
    /// The version's authors as stored ids: `[{"user","token","agent"}]`. A version saved
    /// before authors were recorded has its saver.
    pub fn author_ids(&self) -> Vec<Value> {
        effective_authors(
            &self.authors,
            self.author_id.as_deref(),
            self.token_id.as_deref(),
        )
    }
}

fn effective_authors(authors: &Value, author: Option<&str>, token: Option<&str>) -> Vec<Value> {
    match authors.as_array() {
        Some(a) if !a.is_empty() => a.clone(),
        _ => match author {
            Some(u) => vec![json!({"user": u, "token": token, "agent": token.is_some()})],
            None => Vec::new(),
        },
    }
}

/// The names of the users and tokens that authors refer to.
#[derive(Debug, Default)]
pub struct AuthorNames {
    /// User id to name, for users that still exist (not deleted).
    pub users: HashMap<String, String>,
    pub tokens: HashMap<String, String>,
}

const VERSION_COLUMNS: &str =
    "v.version, v.kind, v.name, v.restored_from, v.created_at, v.size, v.authors, \
     v.author_id, v.token_id";

/// One stored version, as the cap and the thinning see it.
#[derive(Debug, Clone, FromRow)]
struct Row {
    version: i64,
    kind: String,
    name: Option<String>,
    created_at: Time,
    size: i64,
    authors: Value,
    author_id: Option<String>,
    token_id: Option<String>,
}

impl Row {
    /// Kept until the document is deleted, besides the latest (A12).
    fn for_life(&self) -> bool {
        self.name.is_some() || self.kind == "create" || self.kind == "restore"
    }
}

async fn rows(conn: &mut PgConnection, id: &str) -> Result<Vec<Row>> {
    Ok(sqlx::query_as(
        "SELECT version, kind, name, created_at, size, authors, author_id, token_id \
         FROM document_versions WHERE document_id = $1 ORDER BY version",
    )
    .bind(id)
    .fetch_all(conn)
    .await?)
}

/// The oldest versions the cap removes so that `count + adding` versions fit in `keep`:
/// never the latest after the change (`latest_stays` when nothing is added), never a
/// version kept for life.
fn over_cap(rows: &[Row], adding: usize, keep: i64) -> Vec<usize> {
    let keep = keep.max(2) as usize;
    let excess = (rows.len() + adding).saturating_sub(keep);
    let last = rows.len().saturating_sub(1);
    rows.iter()
        .enumerate()
        .filter(|(i, r)| !r.for_life() && (adding > 0 || *i != last))
        .map(|(i, _)| i)
        .take(excess)
        .collect()
}

/// Deletes the versions at `remove` (indexes into `rows`, which is every version of the
/// document in order) and merges their authors into the next retained version.
async fn remove(conn: &mut PgConnection, id: &str, rows: &[Row], remove: &[usize]) -> Result<()> {
    if remove.is_empty() {
        return Ok(());
    }
    let gone: std::collections::BTreeSet<usize> = remove.iter().copied().collect();
    let mut merged: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    for &i in &gone {
        let Some(target) = (i + 1..rows.len()).find(|j| !gone.contains(j)) else {
            continue;
        };
        let r = &rows[i];
        let entry = merged.entry(target).or_insert_with(|| {
            let t = &rows[target];
            effective_authors(&t.authors, t.author_id.as_deref(), t.token_id.as_deref())
        });
        for a in effective_authors(&r.authors, r.author_id.as_deref(), r.token_id.as_deref()) {
            if !entry.contains(&a) {
                entry.push(a);
            }
        }
    }
    for (target, authors) in merged {
        sqlx::query(
            "UPDATE document_versions SET authors = $3 WHERE document_id = $1 AND version = $2",
        )
        .bind(id)
        .bind(rows[target].version)
        .bind(Value::Array(authors))
        .execute(&mut *conn)
        .await?;
    }
    let versions: Vec<i64> = gone.iter().map(|&i| rows[i].version).collect();
    sqlx::query("DELETE FROM document_versions WHERE document_id = $1 AND version = ANY($2)")
        .bind(id)
        .bind(&versions)
        .execute(&mut *conn)
        .await?;
    recompute_images(conn, id).await
}

/// The images of `refs` that one of `readers` could read at this moment (08 "Images
/// (M3-10)", seventh amendment): the server holds it, and it is in the set of a live
/// document the reader can view (owner or grant) or the reader uploaded it. A reader
/// with a token counts as its user within the token's documents. Order is kept.
pub(crate) async fn admit_images(
    conn: &mut PgConnection,
    refs: &[String],
    readers: &[(Option<String>, Option<String>)],
) -> Result<Vec<String>> {
    if refs.is_empty() || readers.is_empty() {
        return Ok(Vec::new());
    }
    let users: Vec<Option<String>> = readers.iter().map(|(u, _)| u.clone()).collect();
    let tokens: Vec<Option<String>> = readers.iter().map(|(_, t)| t.clone()).collect();
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT r.h FROM unnest($1::TEXT[]) WITH ORDINALITY AS r(h, n) \
         WHERE EXISTS (SELECT 1 FROM images i WHERE i.hash = r.h) \
           AND EXISTS ( \
             SELECT 1 FROM unnest($2::TEXT[], $3::TEXT[]) AS a(user_id, token_id) \
             LEFT JOIN tokens t ON t.id = a.token_id \
             JOIN document_images di ON di.hash = r.h \
             JOIN documents d ON d.id = di.document_id \
             WHERE a.user_id IS NOT NULL \
               AND (a.token_id IS NULL \
                    OR (t.user_id = a.user_id AND (t.documents IS NULL OR d.id = ANY(t.documents)))) \
               AND (di.uploaded_by = a.user_id \
                    OR (d.deleted_at IS NULL \
                        AND (d.owner_id = a.user_id \
                             OR EXISTS (SELECT 1 FROM grants g \
                                        WHERE g.document_id = d.id AND g.user_id = a.user_id))))) \
         ORDER BY r.n",
    )
    .bind(refs)
    .bind(&users)
    .bind(&tokens)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().map(|(h,)| h).collect())
}

/// Recomputes a document's image set (08 "Images (M3-10)"): its uploads, and every
/// image a retained version's text refers to that the server holds.
pub(crate) async fn recompute_images(conn: &mut PgConnection, id: &str) -> Result<()> {
    sqlx::query(
        "DELETE FROM document_images di WHERE di.document_id = $1::TEXT AND NOT di.uploaded \
         AND NOT EXISTS (SELECT 1 FROM document_versions v \
                         WHERE v.document_id = $1::TEXT AND di.hash = ANY(v.images))",
    )
    .bind(id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO document_images (document_id, hash, uploaded) \
         SELECT DISTINCT $1::TEXT, r.h, FALSE FROM document_versions v \
         CROSS JOIN LATERAL unnest(v.images) AS r(h) \
         WHERE v.document_id = $1::TEXT AND EXISTS (SELECT 1 FROM images i WHERE i.hash = r.h) \
         ON CONFLICT (document_id, hash) DO NOTHING",
    )
    .bind(id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Holds the cap after a version was added (08 "Retention", DP-12 F1): the oldest
/// versions that the thinning would not keep for life go first.
pub(crate) async fn cap(conn: &mut PgConnection, id: &str, keep: i64) -> Result<()> {
    let rows = rows(conn, id).await?;
    let gone = over_cap(&rows, 0, keep);
    remove(conn, id, &rows, &gone).await
}

/// Which versions the hourly thinning keeps (A12): the latest and those kept for life;
/// of the others all from the last 24 hours, the latest of each hour for 7 days, the
/// latest of each day for 90 days, the latest of each week after that.
fn thinned(rows: &[Row], now: Time) -> Vec<usize> {
    let mut latest_of: HashMap<(u8, i64), usize> = HashMap::new();
    let mut candidates = Vec::new();
    let last = rows.len().saturating_sub(1);
    for (i, r) in rows.iter().enumerate() {
        if i == last || r.for_life() {
            continue;
        }
        let age = now - r.created_at;
        let ts = r.created_at.unix_timestamp();
        let bucket = if age < time::Duration::hours(24) {
            continue;
        } else if age < time::Duration::days(7) {
            (0, ts.div_euclid(3600))
        } else if age < time::Duration::days(90) {
            (1, ts.div_euclid(86_400))
        } else {
            (2, ts.div_euclid(7 * 86_400))
        };
        candidates.push((i, bucket));
        // Rows are in version order, so the last one seen in a bucket is its latest.
        latest_of.insert(bucket, i);
    }
    candidates
        .into_iter()
        .filter(|(i, b)| latest_of[b] != *i)
        .map(|(i, _)| i)
        .collect()
}

impl Store {
    /// Bytes of the versions the cap would remove when one version is added (the
    /// quota check credits them, DP-12 F1).
    pub async fn history_trim_bytes(&self, id: &str, keep: i64) -> Result<i64> {
        let mut conn = self.pool().acquire().await?;
        let rows = rows(&mut conn, id).await?;
        Ok(over_cap(&rows, 1, keep).iter().map(|&i| rows[i].size).sum())
    }

    /// Retained versions, newest first, below `before` when given.
    pub async fn list_versions(
        &self,
        id: &str,
        before: Option<i64>,
        limit: i64,
    ) -> Result<Vec<VersionInfo>> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {VERSION_COLUMNS} FROM document_versions v \
             WHERE v.document_id = $1 AND ($2::BIGINT IS NULL OR v.version < $2) \
             ORDER BY v.version DESC LIMIT $3"
        )))
        .bind(id)
        .bind(before)
        .bind(limit)
        .fetch_all(self.pool())
        .await?)
    }

    pub async fn version_info(&self, id: &str, version: i64) -> Result<Option<VersionInfo>> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {VERSION_COLUMNS} FROM document_versions v \
             WHERE v.document_id = $1 AND v.version = $2"
        )))
        .bind(id)
        .bind(version)
        .fetch_optional(self.pool())
        .await?)
    }

    /// Names a version (`None` removes the name). `None` when it does not exist.
    pub async fn name_version(
        &self,
        id: &str,
        version: i64,
        name: Option<&str>,
    ) -> Result<Option<VersionInfo>> {
        sqlx::query(
            "UPDATE document_versions SET name = $3 WHERE document_id = $1 AND version = $2",
        )
        .bind(id)
        .bind(version)
        .bind(name)
        .execute(self.pool())
        .await?;
        self.version_info(id, version).await
    }

    /// The names of the users and tokens in `authors` (arrays of `{"user","token"}`).
    pub async fn author_names(&self, authors: &[Value]) -> Result<AuthorNames> {
        let mut users = Vec::new();
        let mut tokens = Vec::new();
        for a in authors {
            if let Some(u) = a["user"].as_str() {
                users.push(u.to_owned());
            }
            if let Some(t) = a["token"].as_str() {
                tokens.push(t.to_owned());
            }
        }
        let mut names = AuthorNames::default();
        if !users.is_empty() {
            let rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT id, name FROM users WHERE id = ANY($1) AND deleted_at IS NULL",
            )
            .bind(&users)
            .fetch_all(self.pool())
            .await?;
            names.users = rows.into_iter().collect();
        }
        if !tokens.is_empty() {
            let rows: Vec<(String, String)> =
                sqlx::query_as("SELECT id, name FROM tokens WHERE id = ANY($1)")
                    .bind(&tokens)
                    .fetch_all(self.pool())
                    .await?;
            names.tokens = rows.into_iter().collect();
        }
        Ok(names)
    }

    /// The hourly retention thinning (A12) over every document. Returns the number of
    /// versions removed.
    pub async fn thin_history(&self, now: Time) -> Result<u64> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT v.document_id FROM document_versions v \
             JOIN documents d ON d.id = v.document_id \
             WHERE d.deleted_at IS NULL AND v.kind NOT IN ('create', 'restore') \
             AND v.name IS NULL AND v.created_at < $1",
        )
        .bind(now - time::Duration::hours(24))
        .fetch_all(self.pool())
        .await?;
        let mut removed = 0;
        for id in ids {
            let mut tx = self.pool().begin().await?;
            // Serialises with saves and seals of the same document.
            sqlx::query("SELECT 1 FROM documents WHERE id = $1 FOR UPDATE")
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            let rows = rows(&mut tx, &id).await?;
            let gone = thinned(&rows, now);
            remove(&mut tx, &id, &rows, &gone).await?;
            tx.commit().await?;
            removed += gone.len() as u64;
        }
        // Images no document refers to any more go from storage (disk or S3).
        if removed > 0 {
            self.remove_orphan_images().await?;
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(version: i64, kind: &str, name: Option<&str>, hours_ago: i64, now: Time) -> Row {
        Row {
            version,
            kind: kind.into(),
            name: name.map(Into::into),
            created_at: now - time::Duration::hours(hours_ago),
            size: 10,
            authors: json!([]),
            author_id: None,
            token_id: None,
        }
    }

    #[test]
    fn the_cap_removes_the_oldest_not_kept_for_life() {
        let now = time::OffsetDateTime::UNIX_EPOCH + time::Duration::days(1000);
        let rows = vec![
            row(1, "create", None, 9, now),
            row(2, "save", Some("n"), 8, now),
            row(3, "auto", None, 7, now),
            row(4, "restore", None, 6, now),
            row(5, "auto", None, 5, now),
            row(6, "auto", None, 4, now),
        ];
        assert_eq!(over_cap(&rows, 1, 6), vec![2]);
        assert_eq!(over_cap(&rows, 1, 4), vec![2, 4, 5]);
        // Without adding, the latest stays.
        assert_eq!(over_cap(&rows, 0, 2), vec![2, 4]);
    }

    #[test]
    fn thinning_keeps_one_per_bucket() {
        let now = time::OffsetDateTime::UNIX_EPOCH
            + time::Duration::days(1000)
            + time::Duration::minutes(12 * 60 + 30);
        let rows = vec![
            row(1, "create", None, 24 * 200, now),
            // Two in the same week, long ago.
            row(2, "auto", None, 24 * 200 - 1, now),
            row(3, "auto", None, 24 * 200 - 2, now),
            // Two in the same hour, two days ago.
            row(4, "auto", None, 48, now),
            row(5, "auto", None, 48, now),
            // A named one.
            row(6, "auto", Some("x"), 47, now),
            // The last day: all kept.
            row(7, "auto", None, 2, now),
            row(8, "auto", None, 2, now),
            row(9, "auto", None, 1, now),
        ];
        assert_eq!(thinned(&rows, now), vec![1, 3]);
    }
}
