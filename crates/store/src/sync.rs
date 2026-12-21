//! Storage of real-time sync (08 "Sync protocol contract", "Persistence"): per document
//! the latest CRDT snapshot, the update log after it, the peers the server issued, and
//! sealed versions with their kind and log position. Also the advisory locks that make
//! one process the writer of a document.

use crate::{history, Result, Store, Time};
use serde_json::Value;
use sqlx::postgres::PgConnection;
use sqlx::{Connection, FromRow};

/// The stored snapshot of a document's CRDT state.
#[derive(Debug, Clone, FromRow)]
pub struct DocState {
    pub snapshot: Vec<u8>,
    /// The last log position the snapshot includes.
    pub log_seq: i64,
    pub trimmed: bool,
    pub schema: i32,
}

/// One accepted update in the log.
#[derive(Debug, Clone, FromRow)]
pub struct LoggedUpdate {
    pub log_seq: i64,
    pub bytes: Vec<u8>,
    pub user_id: Option<String>,
    pub token_id: Option<String>,
}

/// A peer the server issued for a document.
#[derive(Debug, Clone, FromRow)]
pub struct PeerRow {
    pub user_id: Option<String>,
    pub token_id: Option<String>,
    pub retired: bool,
}

/// The latest version of a document: its number, the log position its state is (null
/// for versions saved before sync existed), its size.
#[derive(Debug, Clone, FromRow)]
pub struct VersionMark {
    pub version: i64,
    pub log_seq: Option<i64>,
    pub size: i64,
}

/// What `GET /api/test/documents/{id}/storage` reports from the database.
#[derive(Debug, Clone, Default)]
pub struct SyncStorage {
    pub log_seq: i64,
    pub snapshot_seq: i64,
    pub log_rows: i64,
    pub log_bytes: i64,
    pub snapshot_bytes: i64,
    pub trimmed: bool,
}

/// A version to seal (see [`Store::seal_version`]).
pub struct Seal<'a> {
    pub document_id: &'a str,
    pub content: &'a str,
    /// `save`, `restore` or `auto`.
    pub kind: &'a str,
    pub restored_from: Option<i64>,
    pub log_seq: i64,
    pub vv: &'a [u8],
    pub authors: Value,
    pub author_id: Option<&'a str>,
    pub token_id: Option<&'a str>,
    /// The images the content refers to (08 "Images"); only those one of `readers`
    /// could read join the document's set.
    pub images: &'a [String],
    /// The people who made the change: (user, token) pairs.
    pub readers: &'a [(Option<String>, Option<String>)],
    pub now: Time,
    /// Most versions kept (`DIAGROVE_HISTORY_VERSIONS`).
    pub keep: i64,
}

/// An update to log (see [`Store::append_update`]).
pub struct Append<'a> {
    pub document_id: &'a str,
    pub log_seq: i64,
    pub bytes: &'a [u8],
    pub peer: u64,
    pub user_id: Option<&'a str>,
    pub token_id: Option<&'a str>,
    pub now: Time,
}

fn peer_i64(peer: u64) -> i64 {
    peer as i64
}

impl Store {
    pub async fn token_by_id(&self, id: &str) -> Result<Option<crate::Token>> {
        Ok(sqlx::query_as(
            "SELECT id, user_id, name, last4, scope, documents, created_at, last_used_at, expires_at, revoked_at \
             FROM tokens WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?)
    }

    pub async fn doc_state(&self, id: &str) -> Result<Option<DocState>> {
        Ok(sqlx::query_as(
            "SELECT snapshot, log_seq, trimmed, schema FROM doc_states WHERE document_id = $1",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?)
    }

    /// True when the document has a CRDT state (it was opened live or changed since
    /// sync existed).
    pub async fn has_doc_state(&self, id: &str) -> Result<bool> {
        let n: Option<i32> = sqlx::query_scalar("SELECT 1 FROM doc_states WHERE document_id = $1")
            .bind(id)
            .fetch_optional(self.pool())
            .await?;
        Ok(n.is_some())
    }

    /// Stores the first state of a document, built from its latest version. False if
    /// one exists already.
    pub async fn create_doc_state(
        &self,
        id: &str,
        snapshot: &[u8],
        vv: &[u8],
        schema: i32,
        now: Time,
    ) -> Result<bool> {
        let n = sqlx::query(
            "INSERT INTO doc_states (document_id, snapshot, log_seq, vv, schema, updated_at) \
             VALUES ($1, $2, 0, $3, $4, $5) ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(snapshot)
        .bind(vv)
        .bind(schema)
        .bind(now)
        .execute(self.pool())
        .await?
        .rows_affected();
        Ok(n == 1)
    }

    /// Log rows after `log_seq`, in order.
    pub async fn log_after(&self, id: &str, log_seq: i64) -> Result<Vec<LoggedUpdate>> {
        Ok(sqlx::query_as(
            "SELECT log_seq, bytes, user_id, token_id FROM doc_updates \
             WHERE document_id = $1 AND log_seq > $2 ORDER BY log_seq",
        )
        .bind(id)
        .bind(log_seq)
        .fetch_all(self.pool())
        .await?)
    }

    /// Appends one accepted update; committed when this returns.
    pub async fn append_update(&self, a: Append<'_>) -> Result<()> {
        insert_update(self.pool(), &a).await
    }

    /// Replaces the snapshot and deletes the log rows it includes, in one transaction.
    #[allow(clippy::too_many_arguments)]
    pub async fn compact(
        &self,
        id: &str,
        snapshot: &[u8],
        log_seq: i64,
        vv: &[u8],
        trimmed_vv: Option<&[u8]>,
        schema: i32,
        now: Time,
    ) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        sqlx::query(
            "UPDATE doc_states SET snapshot = $2, log_seq = $3, vv = $4, \
             trimmed = trimmed OR $5 IS NOT NULL, trimmed_vv = coalesce($5, trimmed_vv), \
             schema = $6, updated_at = $7 WHERE document_id = $1",
        )
        .bind(id)
        .bind(snapshot)
        .bind(log_seq)
        .bind(vv)
        .bind(trimmed_vv)
        .bind(schema)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM doc_updates WHERE document_id = $1 AND log_seq <= $2")
            .bind(id)
            .bind(log_seq)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Records a peer issued for a document. False if that peer was issued before.
    pub async fn issue_peer(
        &self,
        id: &str,
        peer: u64,
        user_id: Option<&str>,
        token_id: Option<&str>,
        issued_as: &str,
        now: Time,
    ) -> Result<bool> {
        let n = sqlx::query(
            "INSERT INTO doc_peers (document_id, peer, user_id, token_id, issued_as, issued_at) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(peer_i64(peer))
        .bind(user_id)
        .bind(token_id)
        .bind(issued_as)
        .bind(now)
        .execute(self.pool())
        .await?
        .rows_affected();
        Ok(n == 1)
    }

    pub async fn peer(&self, id: &str, peer: u64) -> Result<Option<PeerRow>> {
        Ok(sqlx::query_as(
            "SELECT user_id, token_id, retired FROM doc_peers WHERE document_id = $1 AND peer = $2",
        )
        .bind(id)
        .bind(peer_i64(peer))
        .fetch_optional(self.pool())
        .await?)
    }

    pub async fn retire_peer(&self, id: &str, peer: u64) -> Result<()> {
        sqlx::query("UPDATE doc_peers SET retired = TRUE WHERE document_id = $1 AND peer = $2")
            .bind(id)
            .bind(peer_i64(peer))
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn latest_version(&self, id: &str) -> Result<Option<VersionMark>> {
        Ok(sqlx::query_as(
            "SELECT v.version, v.log_seq, v.size FROM documents d \
             JOIN document_versions v ON v.document_id = d.id AND v.version = d.current_version \
             WHERE d.id = $1 AND d.deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?)
    }

    /// The highest log position stored for a document (in the log or in its snapshot).
    pub async fn last_log_seq(&self, id: &str) -> Result<Option<i64>> {
        Ok(sqlx::query_scalar(
            "SELECT greatest(s.log_seq, coalesce((SELECT max(u.log_seq) FROM doc_updates u \
             WHERE u.document_id = s.document_id), 0)) FROM doc_states s WHERE s.document_id = $1",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?)
    }

    /// Seals a new version of a live document (08 "Version history") and keeps at most
    /// `keep` versions, as a save does. With `update`, the update is logged in the same
    /// transaction (a whole-document save or a restore). Returns the version, or
    /// `None` when the document is gone.
    pub async fn seal_version(
        &self,
        s: Seal<'_>,
        update: Option<Append<'_>>,
    ) -> Result<Option<i64>> {
        let size = s.content.len() as i64;
        let mut tx = self.pool().begin().await?;
        let current: Option<i64> = sqlx::query_scalar(
            "SELECT current_version FROM documents WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(s.document_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(current) = current else {
            return Ok(None);
        };
        if let Some(a) = &update {
            insert_update(&mut *tx, a).await?;
        }
        let next = current + 1;
        let images = history::admit_images(&mut tx, s.images, s.readers).await?;
        sqlx::query(
            "INSERT INTO document_versions (document_id, version, content, size, created_at, \
             author_id, token_id, kind, restored_from, log_seq, vv, authors, images) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(s.document_id)
        .bind(next)
        .bind(s.content)
        .bind(size)
        .bind(s.now)
        .bind(s.author_id)
        .bind(s.token_id)
        .bind(s.kind)
        .bind(s.restored_from)
        .bind(s.log_seq)
        .bind(s.vv)
        .bind(&s.authors)
        .bind(&images)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE documents SET current_version = $2, size = $3, updated_at = $4 WHERE id = $1",
        )
        .bind(s.document_id)
        .bind(next)
        .bind(size)
        .bind(s.now)
        .execute(&mut *tx)
        .await?;
        history::cap(&mut tx, s.document_id, s.keep).await?;
        history::recompute_images(&mut tx, s.document_id).await?;
        tx.commit().await?;
        Ok(Some(next))
    }

    pub async fn sync_storage(&self, id: &str) -> Result<SyncStorage> {
        let row: Option<(i64, i64, bool)> = sqlx::query_as(
            "SELECT log_seq, length(snapshot)::BIGINT, trimmed FROM doc_states WHERE document_id = $1",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        let Some((snapshot_seq, snapshot_bytes, trimmed)) = row else {
            return Ok(SyncStorage::default());
        };
        let (rows, bytes, max): (i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT count(*), coalesce(sum(length(bytes)), 0)::BIGINT, max(log_seq) \
             FROM doc_updates WHERE document_id = $1",
        )
        .bind(id)
        .fetch_one(self.pool())
        .await?;
        Ok(SyncStorage {
            log_seq: max.unwrap_or(snapshot_seq).max(snapshot_seq),
            snapshot_seq,
            log_rows: rows,
            log_bytes: bytes,
            snapshot_bytes,
            trimmed,
        })
    }

    /// A connection of its own for the documents' advisory locks (08 "Persistence",
    /// one writer). Locks are per session, so they all live on this connection and
    /// go with it.
    pub async fn lock_connection(&self) -> Result<DocLocks> {
        let conn = self.pool().acquire().await?.detach();
        Ok(DocLocks {
            conn: tokio::sync::Mutex::new(conn),
        })
    }
}

async fn insert_update<'e, E>(e: E, a: &Append<'_>) -> Result<()>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query(
        "INSERT INTO doc_updates (document_id, log_seq, bytes, peer, user_id, token_id, received_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(a.document_id)
    .bind(a.log_seq)
    .bind(a.bytes)
    .bind(peer_i64(a.peer))
    .bind(a.user_id)
    .bind(a.token_id)
    .bind(a.now)
    .execute(e)
    .await?;
    Ok(())
}

/// Postgres advisory locks on document ids, held on one connection.
pub struct DocLocks {
    conn: tokio::sync::Mutex<PgConnection>,
}

/// The advisory lock key of a document: the first 8 bytes of SHA-256 of its id.
fn lock_key(id: &str) -> i64 {
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(format!("diagrove-doc:{id}").as_bytes());
    i64::from_be_bytes(d[..8].try_into().expect("8 bytes"))
}

impl DocLocks {
    /// Takes the document's lock; false when another process holds it.
    pub async fn try_lock(&self, id: &str) -> Result<bool> {
        let mut c = self.conn.lock().await;
        Ok(sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(lock_key(id))
            .fetch_one(&mut *c)
            .await?)
    }

    pub async fn unlock(&self, id: &str) -> Result<()> {
        let mut c = self.conn.lock().await;
        let _: bool = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
            .bind(lock_key(id))
            .fetch_one(&mut *c)
            .await?;
        Ok(())
    }

    /// True while the connection holding the locks answers.
    pub async fn alive(&self) -> bool {
        let mut c = self.conn.lock().await;
        c.ping().await.is_ok()
    }
}
