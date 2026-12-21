//! Postgres storage for the Diagrove server (docs/specs/08-collaboration-and-server.md,
//! "Storage").
//!
//! Queries are built at run time (`sqlx::query_as`) and are not checked against a
//! database at compile time, so the workspace builds without a database or an offline
//! query cache. The integration tests in `crates/server/tests` run every query against
//! a real Postgres.
//!
//! Every time stored here is passed in by the caller from the server's clock; no query
//! uses `now()`, so a test clock moves expiry and purges consistently.

mod history;
mod images;
mod s3;
mod sync;

use serde::Serialize;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::FromRow;
use std::path::{Path, PathBuf};
use time::{Duration, OffsetDateTime};

pub use history::{AuthorNames, VersionInfo};
pub use images::{ImageDir, ImageStore};
pub use s3::{S3Config, S3Images};
pub use sync::{Append, DocLocks, DocState, LoggedUpdate, PeerRow, Seal, SyncStorage, VersionMark};

pub type Time = OffsetDateTime;

/// How long an account deleted by its user keeps its documents (08, "Account export and
/// deletion").
pub const DELETION_GRACE_DAYS: i64 = 30;
/// How long audit rows are kept (08, "Audit").
pub const AUDIT_RETENTION_DAYS: i64 = 365;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("file storage: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, FromRow)]
pub struct User {
    pub id: String,
    pub email: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub admin: bool,
    pub created_at: Time,
    pub disabled_at: Option<Time>,
    pub deleted_at: Option<Time>,
}

impl User {
    pub fn disabled(&self) -> bool {
        self.disabled_at.is_some() || self.deleted_at.is_some()
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct Identity {
    pub id: String,
    pub user_id: String,
    pub provider: String,
    pub subject: String,
    pub email: Option<String>,
    pub email_verified: bool,
    pub created_at: Time,
}

#[derive(Debug, Clone, FromRow)]
pub struct Session {
    pub id_hash: String,
    pub user_id: String,
    pub csrf: String,
    pub created_at: Time,
    pub last_seen_at: Time,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Usage {
    pub documents: i64,
    pub bytes: i64,
}

/// A live (not deleted) document with what access checks need about its owner.
#[derive(Debug, Clone, FromRow)]
pub struct Document {
    pub id: String,
    pub owner_id: String,
    pub owner_name: String,
    pub owner_disabled: bool,
    pub title: String,
    pub current_version: i64,
    pub size: i64,
    pub created_at: Time,
    pub updated_at: Time,
}

/// A document as listed for one user, with that user's role.
#[derive(Debug, Clone, FromRow)]
pub struct ListedDocument {
    #[sqlx(flatten)]
    pub doc: Document,
    pub role: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct Grant {
    pub id: String,
    pub document_id: String,
    pub user_id: Option<String>,
    pub email: String,
    pub role: String,
    pub created_at: Time,
    pub user_name: Option<String>,
    pub user_email: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct Link {
    pub id: String,
    pub document_id: String,
    pub role: String,
    pub created_at: Time,
    pub expires_at: Option<Time>,
    pub revoked_at: Option<Time>,
}

impl Link {
    pub fn live(&self, now: Time) -> bool {
        self.revoked_at.is_none() && self.expires_at.is_none_or(|e| e > now)
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct Token {
    pub id: String,
    pub user_id: String,
    pub name: String,
    pub last4: String,
    pub scope: String,
    pub documents: Option<Vec<String>>,
    pub created_at: Time,
    pub last_used_at: Option<Time>,
    pub expires_at: Option<Time>,
    pub revoked_at: Option<Time>,
}

#[derive(Debug, Clone, FromRow)]
pub struct Image {
    pub hash: String,
    pub size: i64,
    pub mime: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct Invite {
    pub id: String,
    pub email: String,
    pub created_at: Time,
    pub used_at: Option<Time>,
}

#[derive(Debug, Clone, FromRow)]
pub struct BlockedDomain {
    pub domain: String,
    pub created_at: Time,
}

/// One audit row. `detail` must never hold a token, a cookie, a code or a secret.
#[derive(Debug, Clone)]
pub struct AuditEntry<'a> {
    pub at: Time,
    pub actor_kind: &'a str,
    pub actor_id: Option<&'a str>,
    pub ip: Option<&'a str>,
    pub action: &'a str,
    pub target: Option<&'a str>,
    pub detail: serde_json::Value,
}

#[derive(Debug, Clone, FromRow)]
pub struct AuditRow {
    pub id: i64,
    pub at: Time,
    pub actor_kind: String,
    pub actor_id: Option<String>,
    pub ip: Option<String>,
    pub action: String,
    pub target: Option<String>,
    pub detail: serde_json::Value,
}

/// Result of a save made from a given version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved(i64),
    Stale(i64),
    Missing,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PurgeReport {
    pub documents: u64,
    pub images: u64,
    pub sessions: u64,
    pub audit_rows: u64,
}

macro_rules! doc_columns {
    () => {
        "d.id, d.owner_id, u.name AS owner_name, \
     (u.disabled_at IS NOT NULL OR u.deleted_at IS NOT NULL) AS owner_disabled, \
     d.title, d.current_version, d.size, d.created_at, d.updated_at"
    };
}

macro_rules! grant_columns {
    () => {
        "g.id, g.document_id, g.user_id, g.email, g.role, g.created_at, \
     u.name AS user_name, u.email AS user_email"
    };
}

#[derive(Clone)]
pub struct Store {
    pool: PgPool,
    images: ImageStore,
}

impl Store {
    /// Connects and applies the migrations in `migrations/`; images under
    /// `data_dir/images`.
    pub async fn connect(database_url: &str, data_dir: &Path) -> Result<Self> {
        Self::connect_with(database_url, data_dir, None).await
    }

    /// As `connect`, with images in an S3 bucket when `s3` is given (the directory
    /// still serves images written before; see `ImageStore`).
    pub async fn connect_with(
        database_url: &str,
        data_dir: &Path,
        s3: Option<S3Config>,
    ) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(16)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect(database_url)
            .await?;
        sqlx::migrate!("../../migrations").run(&pool).await?;
        let dir = ImageDir::open(data_dir.join("images")).await?;
        let images = match s3 {
            None => ImageStore::Dir(dir),
            Some(c) => ImageStore::S3 {
                bucket: S3Images::new(c)?,
                dir,
            },
        };
        Ok(Store { pool, images })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub fn images(&self) -> &ImageStore {
        &self.images
    }

    pub async fn ping(&self) -> bool {
        sqlx::query("SELECT 1").execute(&self.pool).await.is_ok()
    }

    // Users.

    pub async fn user(&self, id: &str) -> Result<Option<User>> {
        Ok(sqlx::query_as("SELECT * FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    pub async fn user_by_email(&self, email: &str) -> Result<Option<User>> {
        Ok(
            sqlx::query_as("SELECT * FROM users WHERE lower(email) = lower($1)")
                .bind(email)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_user(
        &self,
        id: &str,
        email: &str,
        name: &str,
        avatar_url: Option<&str>,
        admin: bool,
        now: Time,
    ) -> Result<User> {
        Ok(sqlx::query_as(
            "INSERT INTO users (id, email, name, avatar_url, admin, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING *",
        )
        .bind(id)
        .bind(email)
        .bind(name)
        .bind(avatar_url)
        .bind(admin)
        .bind(now)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Refreshes name and avatar from the provider; empty values keep the old ones.
    pub async fn update_profile(
        &self,
        id: &str,
        name: &str,
        avatar_url: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE users SET name = CASE WHEN $2 = '' THEN name ELSE $2 END, \
             avatar_url = coalesce($3, avatar_url) WHERE id = $1",
        )
        .bind(id)
        .bind(name)
        .bind(avatar_url)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn set_admin(&self, id: &str) -> Result<()> {
        sqlx::query("UPDATE users SET admin = TRUE WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Disables an account and ends its sessions at once.
    pub async fn disable_user(&self, id: &str, now: Time) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE users SET disabled_at = coalesce(disabled_at, $2) WHERE id = $1")
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM sessions WHERE user_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Re-enables an account, including one its user deleted within the grace period.
    pub async fn enable_user(&self, id: &str) -> Result<()> {
        sqlx::query("UPDATE users SET disabled_at = NULL, deleted_at = NULL WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Account deletion by its user: disabled now, documents purged after the grace
    /// period. Sessions end and tokens are revoked.
    pub async fn delete_account(&self, id: &str, now: Time) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "UPDATE users SET deleted_at = $2, disabled_at = coalesce(disabled_at, $2) \
             WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM sessions WHERE user_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        // Tokens are kept: a disabled user's token answers 403 `disabled` (08) until the
        // purge removes them with the account's documents.
        tx.commit().await?;
        Ok(())
    }

    pub async fn search_users(&self, q: &str) -> Result<Vec<User>> {
        let pattern = format!(
            "%{}%",
            q.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        Ok(sqlx::query_as(
            "SELECT * FROM users WHERE email ILIKE $1 OR name ILIKE $1 \
             ORDER BY created_at DESC, id LIMIT 500",
        )
        .bind(pattern)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn usage(&self, user_id: &str) -> Result<Usage> {
        let row: Option<(i64, i64)> = sqlx::query_as(
            "SELECT documents::BIGINT, bytes::BIGINT FROM quotas_used WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row
            .map(|(documents, bytes)| Usage { documents, bytes })
            .unwrap_or_default())
    }

    /// Disables every enabled account whose email is on `domain`; returns their ids.
    pub async fn disable_domain(&self, domain: &str, now: Time) -> Result<Vec<String>> {
        let ids: Vec<(String,)> = sqlx::query_as(
            "SELECT id FROM users WHERE disabled_at IS NULL \
             AND lower(split_part(email, '@', 2)) = lower($1)",
        )
        .bind(domain)
        .fetch_all(&self.pool)
        .await?;
        let ids: Vec<String> = ids.into_iter().map(|(id,)| id).collect();
        for id in &ids {
            self.disable_user(id, now).await?;
        }
        Ok(ids)
    }

    // Identities.

    pub async fn identity(&self, provider: &str, subject: &str) -> Result<Option<Identity>> {
        Ok(
            sqlx::query_as("SELECT * FROM identities WHERE provider = $1 AND subject = $2")
                .bind(provider)
                .bind(subject)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    pub async fn identities_of(&self, user_id: &str) -> Result<Vec<Identity>> {
        Ok(
            sqlx::query_as("SELECT * FROM identities WHERE user_id = $1 ORDER BY created_at, id")
                .bind(user_id)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn add_identity(
        &self,
        id: &str,
        user_id: &str,
        provider: &str,
        subject: &str,
        email: Option<&str>,
        verified: bool,
        now: Time,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO identities (id, user_id, provider, subject, email, email_verified, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(user_id)
        .bind(provider)
        .bind(subject)
        .bind(email)
        .bind(verified)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn update_identity_email(
        &self,
        id: &str,
        email: Option<&str>,
        verified: bool,
    ) -> Result<()> {
        sqlx::query("UPDATE identities SET email = $2, email_verified = $3 WHERE id = $1")
            .bind(id)
            .bind(email)
            .bind(verified)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // Sessions.

    #[allow(clippy::too_many_arguments)]
    pub async fn create_session(
        &self,
        id_hash: &str,
        user_id: &str,
        csrf: &str,
        now: Time,
        ip: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO sessions (id_hash, user_id, csrf, created_at, last_seen_at, ip, user_agent) \
             VALUES ($1, $2, $3, $4, $4, $5, $6)",
        )
        .bind(id_hash)
        .bind(user_id)
        .bind(csrf)
        .bind(now)
        .bind(ip)
        .bind(user_agent)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn session(&self, id_hash: &str) -> Result<Option<Session>> {
        Ok(sqlx::query_as(
            "SELECT id_hash, user_id, csrf, created_at, last_seen_at FROM sessions WHERE id_hash = $1",
        )
        .bind(id_hash)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn touch_session(&self, id_hash: &str, now: Time, ip: Option<&str>) -> Result<()> {
        sqlx::query(
            "UPDATE sessions SET last_seen_at = $2, ip = coalesce($3, ip) WHERE id_hash = $1",
        )
        .bind(id_hash)
        .bind(now)
        .bind(ip)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn delete_session(&self, id_hash: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE id_hash = $1")
            .bind(id_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // Documents.

    #[allow(clippy::too_many_arguments)]
    pub async fn create_document(
        &self,
        id: &str,
        owner_id: &str,
        title: &str,
        content: &str,
        author_id: &str,
        token_id: Option<&str>,
        images: &[String],
        now: Time,
    ) -> Result<i64> {
        let size = content.len() as i64;
        let mut tx = self.pool.begin().await?;
        let readers = [(Some(author_id.to_owned()), token_id.map(str::to_owned))];
        let images = history::admit_images(&mut tx, images, &readers).await?;
        sqlx::query(
            "INSERT INTO documents (id, owner_id, title, current_version, size, created_at, updated_at) \
             VALUES ($1, $2, $3, 1, $4, $5, $5)",
        )
        .bind(id)
        .bind(owner_id)
        .bind(title)
        .bind(size)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO document_versions (document_id, version, content, size, created_at, author_id, token_id, kind, images) \
             VALUES ($1, 1, $2, $3, $4, $5, $6, 'create', $7)",
        )
        .bind(id)
        .bind(content)
        .bind(size)
        .bind(now)
        .bind(author_id)
        .bind(token_id)
        .bind(&images)
        .execute(&mut *tx)
        .await?;
        history::recompute_images(&mut tx, id).await?;
        tx.commit().await?;
        Ok(1)
    }

    pub async fn document(&self, id: &str) -> Result<Option<Document>> {
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            doc_columns!(),
            " FROM documents d JOIN users u ON u.id = d.owner_id \
             WHERE d.id = $1 AND d.deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// The current `.drawio` text and its version.
    pub async fn document_content(&self, id: &str) -> Result<Option<(String, i64)>> {
        Ok(sqlx::query_as(
            "SELECT v.content, v.version FROM documents d \
             JOIN document_versions v ON v.document_id = d.id AND v.version = d.current_version \
             WHERE d.id = $1 AND d.deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// The text of one stored version of a live document.
    pub async fn version_content(&self, id: &str, version: i64) -> Result<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT v.content FROM document_versions v JOIN documents d ON d.id = v.document_id \
             WHERE v.document_id = $1 AND v.version = $2 AND d.deleted_at IS NULL",
        )
        .bind(id)
        .bind(version)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Saves a new version if `base_version` is still current, then keeps at most
    /// `keep` versions of the document (08 "Retention": the oldest versions not kept for
    /// life go first).
    #[allow(clippy::too_many_arguments)]
    pub async fn save_document(
        &self,
        id: &str,
        base_version: i64,
        content: &str,
        author_id: &str,
        token_id: Option<&str>,
        now: Time,
        keep: i64,
    ) -> Result<SaveOutcome> {
        let size = content.len() as i64;
        let mut tx = self.pool.begin().await?;
        let current: Option<(i64,)> = sqlx::query_as(
            "SELECT current_version FROM documents WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((current,)) = current else {
            return Ok(SaveOutcome::Missing);
        };
        if current != base_version {
            return Ok(SaveOutcome::Stale(current));
        }
        let next = current + 1;
        sqlx::query(
            "INSERT INTO document_versions (document_id, version, content, size, created_at, author_id, token_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(next)
        .bind(content)
        .bind(size)
        .bind(now)
        .bind(author_id)
        .bind(token_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE documents SET current_version = $2, size = $3, updated_at = $4 WHERE id = $1",
        )
        .bind(id)
        .bind(next)
        .bind(size)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        history::cap(&mut tx, id, keep).await?;
        tx.commit().await?;
        Ok(SaveOutcome::Saved(next))
    }

    pub async fn rename_document(&self, id: &str, title: &str, now: Time) -> Result<()> {
        sqlx::query("UPDATE documents SET title = $2, updated_at = $3 WHERE id = $1")
            .bind(id)
            .bind(title)
            .bind(now)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Deletes a document with its versions, grants, links and image references; images
    /// no document uses any more are removed from disk.
    pub async fn delete_document(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM documents WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        self.remove_orphan_images().await?;
        Ok(())
    }

    /// Deletes everything a user owns (admin "delete content", and the purge).
    pub async fn delete_owned_documents(&self, user_id: &str) -> Result<u64> {
        let n = sqlx::query("DELETE FROM documents WHERE owner_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        self.remove_orphan_images().await?;
        Ok(n)
    }

    pub async fn list_owned(&self, user_id: &str) -> Result<Vec<ListedDocument>> {
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            doc_columns!(),
            ", 'owner' AS role FROM documents d JOIN users u ON u.id = d.owner_id \
             WHERE d.owner_id = $1 AND d.deleted_at IS NULL ORDER BY d.updated_at DESC, d.id"
        ))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Documents shared with the user by a grant, excluding those whose owner is
    /// disabled.
    pub async fn list_shared(&self, user_id: &str) -> Result<Vec<ListedDocument>> {
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            doc_columns!(),
            ", g.role FROM grants g \
             JOIN documents d ON d.id = g.document_id JOIN users u ON u.id = d.owner_id \
             WHERE g.user_id = $1 AND d.deleted_at IS NULL AND d.owner_id <> $1 \
               AND u.disabled_at IS NULL AND u.deleted_at IS NULL \
             ORDER BY d.updated_at DESC, d.id"
        ))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?)
    }

    // Grants.

    pub async fn grants(&self, document_id: &str) -> Result<Vec<Grant>> {
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            grant_columns!(),
            " FROM grants g LEFT JOIN users u ON u.id = g.user_id \
             WHERE g.document_id = $1 ORDER BY g.created_at, g.id"
        ))
        .bind(document_id)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn grant(&self, document_id: &str, grant_id: &str) -> Result<Option<Grant>> {
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            grant_columns!(),
            " FROM grants g LEFT JOIN users u ON u.id = g.user_id \
             WHERE g.document_id = $1 AND g.id = $2"
        ))
        .bind(document_id)
        .bind(grant_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// The role a user holds on a document by grant, if any.
    pub async fn user_grant_role(
        &self,
        document_id: &str,
        user_id: &str,
    ) -> Result<Option<String>> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT role FROM grants WHERE document_id = $1 AND user_id = $2")
                .bind(document_id)
                .bind(user_id)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(r,)| r))
    }

    /// Inserts a grant; returns `None` when the document already has one for that email.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_grant(
        &self,
        id: &str,
        document_id: &str,
        user_id: Option<&str>,
        email: &str,
        role: &str,
        now: Time,
    ) -> Result<Option<Grant>> {
        let inserted = sqlx::query(
            "INSERT INTO grants (id, document_id, user_id, email, role, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(document_id)
        .bind(user_id)
        .bind(email)
        .bind(role)
        .bind(now)
        .execute(&self.pool)
        .await?
        .rows_affected();
        if inserted == 0 {
            return Ok(None);
        }
        self.grant(document_id, id).await
    }

    pub async fn set_grant_role(
        &self,
        document_id: &str,
        grant_id: &str,
        role: &str,
    ) -> Result<()> {
        sqlx::query("UPDATE grants SET role = $3 WHERE document_id = $1 AND id = $2")
            .bind(document_id)
            .bind(grant_id)
            .bind(role)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete_grant(&self, document_id: &str, grant_id: &str) -> Result<bool> {
        Ok(
            sqlx::query("DELETE FROM grants WHERE document_id = $1 AND id = $2")
                .bind(document_id)
                .bind(grant_id)
                .execute(&self.pool)
                .await?
                .rows_affected()
                > 0,
        )
    }

    /// Gives the user at least `editor` on the document (edit links). Never lowers a
    /// role. Returns true when a grant was created or raised.
    pub async fn ensure_editor_grant(
        &self,
        grant_id: &str,
        document_id: &str,
        user_id: &str,
        email: &str,
        now: Time,
    ) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let existing: Option<(String, String)> = sqlx::query_as(
            "SELECT id, role FROM grants WHERE document_id = $1 \
             AND (user_id = $2 OR lower(email) = lower($3)) FOR UPDATE",
        )
        .bind(document_id)
        .bind(user_id)
        .bind(email)
        .fetch_optional(&mut *tx)
        .await?;
        let changed = match existing {
            Some((_, role)) if role == "editor" => false,
            Some((id, _)) => {
                sqlx::query("UPDATE grants SET role = 'editor', user_id = $2 WHERE id = $1")
                    .bind(id)
                    .bind(user_id)
                    .execute(&mut *tx)
                    .await?;
                true
            }
            None => {
                sqlx::query(
                    "INSERT INTO grants (id, document_id, user_id, email, role, created_at) \
                     VALUES ($1, $2, $3, $4, 'editor', $5)",
                )
                .bind(grant_id)
                .bind(document_id)
                .bind(user_id)
                .bind(email)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                true
            }
        };
        tx.commit().await?;
        Ok(changed)
    }

    /// Turns pending grants for this email into grants to the user. Returns how many.
    pub async fn apply_pending_grants(&self, user_id: &str, email: &str) -> Result<u64> {
        Ok(sqlx::query(
            "UPDATE grants SET user_id = $1 WHERE user_id IS NULL AND lower(email) = lower($2)",
        )
        .bind(user_id)
        .bind(email)
        .execute(&self.pool)
        .await?
        .rows_affected())
    }

    pub async fn has_pending_grant(&self, email: &str) -> Result<bool> {
        let row: Option<(i32,)> = sqlx::query_as(
            "SELECT 1 FROM grants WHERE user_id IS NULL AND lower(email) = lower($1) LIMIT 1",
        )
        .bind(email)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.is_some())
    }

    // Links.

    pub async fn links(&self, document_id: &str) -> Result<Vec<Link>> {
        Ok(
            sqlx::query_as("SELECT * FROM links WHERE document_id = $1 ORDER BY created_at, id")
                .bind(document_id)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    pub async fn link(&self, id: &str) -> Result<Option<Link>> {
        Ok(sqlx::query_as("SELECT * FROM links WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    pub async fn create_link(
        &self,
        id: &str,
        document_id: &str,
        role: &str,
        expires_at: Option<Time>,
        now: Time,
    ) -> Result<Link> {
        Ok(sqlx::query_as(
            "INSERT INTO links (id, document_id, role, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5) RETURNING *",
        )
        .bind(id)
        .bind(document_id)
        .bind(role)
        .bind(now)
        .bind(expires_at)
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn revoke_link(&self, document_id: &str, id: &str, now: Time) -> Result<bool> {
        Ok(sqlx::query(
            "UPDATE links SET revoked_at = coalesce(revoked_at, $3) WHERE document_id = $1 AND id = $2",
        )
        .bind(document_id)
        .bind(id)
        .bind(now)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0)
    }

    // Tokens.

    pub async fn tokens(&self, user_id: &str) -> Result<Vec<Token>> {
        Ok(sqlx::query_as(
            "SELECT id, user_id, name, last4, scope, documents, created_at, last_used_at, expires_at, revoked_at \
             FROM tokens WHERE user_id = $1 AND revoked_at IS NULL ORDER BY created_at DESC, id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_token(
        &self,
        id: &str,
        user_id: &str,
        name: &str,
        hash: &str,
        last4: &str,
        scope: &str,
        documents: Option<&[String]>,
        expires_at: Option<Time>,
        now: Time,
    ) -> Result<Token> {
        Ok(sqlx::query_as(
            "INSERT INTO tokens (id, user_id, name, hash, last4, scope, documents, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             RETURNING id, user_id, name, last4, scope, documents, created_at, last_used_at, expires_at, revoked_at",
        )
        .bind(id)
        .bind(user_id)
        .bind(name)
        .bind(hash)
        .bind(last4)
        .bind(scope)
        .bind(documents)
        .bind(now)
        .bind(expires_at)
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn token_by_hash(&self, hash: &str) -> Result<Option<Token>> {
        Ok(sqlx::query_as(
            "SELECT id, user_id, name, last4, scope, documents, created_at, last_used_at, expires_at, revoked_at \
             FROM tokens WHERE hash = $1",
        )
        .bind(hash)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn revoke_token(&self, user_id: &str, id: &str, now: Time) -> Result<bool> {
        Ok(sqlx::query(
            "UPDATE tokens SET revoked_at = $3 WHERE user_id = $1 AND id = $2 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .bind(id)
        .bind(now)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0)
    }

    /// Records a use; returns true on the first use of the token on this UTC day.
    pub async fn touch_token(&self, id: &str, now: Time) -> Result<bool> {
        let previous: Option<(Option<Time>,)> = sqlx::query_as(
            "WITH old AS (SELECT last_used_at FROM tokens WHERE id = $1) \
             UPDATE tokens SET last_used_at = $2 WHERE id = $1 \
             RETURNING (SELECT last_used_at FROM old)",
        )
        .bind(id)
        .bind(now)
        .fetch_optional(&self.pool)
        .await?;
        Ok(match previous {
            Some((Some(last),)) => last.date() != now.date(),
            _ => true,
        })
    }

    // Images.

    /// Stores image bytes under their hash and records that the document uses them.
    pub async fn attach_image(
        &self,
        document_id: &str,
        uploaded_by: &str,
        hash: &str,
        bytes: &[u8],
        mime: &str,
        now: Time,
    ) -> Result<()> {
        self.images.write(hash, bytes).await?;
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO images (hash, size, mime, created_at) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (hash) DO NOTHING",
        )
        .bind(hash)
        .bind(bytes.len() as i64)
        .bind(mime)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        // An upload stays in the document's image set for its life (08 "Images").
        sqlx::query(
            "INSERT INTO document_images (document_id, hash, uploaded, uploaded_by) VALUES ($1, $2, TRUE, $3) \
             ON CONFLICT (document_id, hash) DO UPDATE SET uploaded = TRUE, \
             uploaded_by = coalesce(document_images.uploaded_by, $3)",
        )
        .bind(document_id)
        .bind(hash)
        .bind(uploaded_by)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn image(&self, hash: &str) -> Result<Option<Image>> {
        Ok(
            sqlx::query_as("SELECT hash, size, mime FROM images WHERE hash = $1")
                .bind(hash)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    /// Whether a user already owns a live document using this image (then it does not
    /// count against the quota again).
    pub async fn owner_has_image(&self, owner_id: &str, hash: &str) -> Result<bool> {
        let row: Option<(i32,)> = sqlx::query_as(
            "SELECT 1 FROM document_images di JOIN documents d ON d.id = di.document_id \
             WHERE d.owner_id = $1 AND d.deleted_at IS NULL AND di.hash = $2 LIMIT 1",
        )
        .bind(owner_id)
        .bind(hash)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.is_some())
    }

    pub async fn document_images(&self, document_id: &str) -> Result<Vec<Image>> {
        Ok(sqlx::query_as(
            "SELECT i.hash, i.size, i.mime FROM document_images di JOIN images i ON i.hash = di.hash \
             WHERE di.document_id = $1 ORDER BY i.hash",
        )
        .bind(document_id)
        .fetch_all(&self.pool)
        .await?)
    }

    /// An image in a document's image set.
    pub async fn document_image(&self, document_id: &str, hash: &str) -> Result<Option<Image>> {
        Ok(sqlx::query_as(
            "SELECT i.hash, i.size, i.mime FROM document_images di JOIN images i ON i.hash = di.hash \
             JOIN documents d ON d.id = di.document_id \
             WHERE di.document_id = $1 AND di.hash = $2 AND d.deleted_at IS NULL",
        )
        .bind(document_id)
        .bind(hash)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Live documents that reference an image.
    pub async fn documents_using_image(&self, hash: &str) -> Result<Vec<String>> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT d.id FROM document_images di JOIN documents d ON d.id = di.document_id \
             WHERE di.hash = $1 AND d.deleted_at IS NULL ORDER BY d.id",
        )
        .bind(hash)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    pub async fn read_image(&self, hash: &str) -> Result<Vec<u8>> {
        Ok(self.images.read(hash).await?)
    }

    pub(crate) async fn remove_orphan_images(&self) -> Result<u64> {
        let orphans: Vec<(String,)> = sqlx::query_as(
            "DELETE FROM images i WHERE NOT EXISTS \
             (SELECT 1 FROM document_images di WHERE di.hash = i.hash) RETURNING hash",
        )
        .fetch_all(&self.pool)
        .await?;
        for (hash,) in &orphans {
            self.images.remove(hash).await?;
        }
        Ok(orphans.len() as u64)
    }

    // Settings and blocked domains.

    pub async fn setting(&self, key: &str) -> Result<Option<serde_json::Value>> {
        let row: Option<(serde_json::Value,)> =
            sqlx::query_as("SELECT value FROM settings WHERE key = $1")
                .bind(key)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(v,)| v))
    }

    pub async fn set_setting(&self, key: &str, value: &serde_json::Value) -> Result<()> {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES ($1, $2) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn blocked_domains(&self) -> Result<Vec<BlockedDomain>> {
        Ok(
            sqlx::query_as("SELECT * FROM blocked_domains ORDER BY domain")
                .fetch_all(&self.pool)
                .await?,
        )
    }

    pub async fn is_blocked_domain(&self, domain: &str) -> Result<bool> {
        let row: Option<(i32,)> =
            sqlx::query_as("SELECT 1 FROM blocked_domains WHERE domain = lower($1)")
                .bind(domain)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.is_some())
    }

    /// Returns false when the domain was already blocked.
    pub async fn add_blocked_domain(&self, domain: &str, now: Time) -> Result<bool> {
        Ok(sqlx::query(
            "INSERT INTO blocked_domains (domain, created_at) VALUES (lower($1), $2) ON CONFLICT DO NOTHING",
        )
        .bind(domain)
        .bind(now)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0)
    }

    pub async fn remove_blocked_domain(&self, domain: &str) -> Result<bool> {
        Ok(
            sqlx::query("DELETE FROM blocked_domains WHERE domain = lower($1)")
                .bind(domain)
                .execute(&self.pool)
                .await?
                .rows_affected()
                > 0,
        )
    }

    // Invites.

    pub async fn invites(&self) -> Result<Vec<Invite>> {
        Ok(sqlx::query_as(
            "SELECT id, email, created_at, used_at FROM invites ORDER BY created_at, id",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Returns `None` when that email is already invited.
    pub async fn create_invite(
        &self,
        id: &str,
        email: &str,
        created_by: &str,
        now: Time,
    ) -> Result<Option<Invite>> {
        Ok(sqlx::query_as(
            "INSERT INTO invites (id, email, created_at, created_by) VALUES ($1, $2, $3, $4) \
             ON CONFLICT DO NOTHING RETURNING id, email, created_at, used_at",
        )
        .bind(id)
        .bind(email)
        .bind(now)
        .bind(created_by)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn delete_invite(&self, id: &str) -> Result<bool> {
        Ok(sqlx::query("DELETE FROM invites WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected()
            > 0)
    }

    pub async fn is_invited(&self, email: &str) -> Result<bool> {
        let row: Option<(i32,)> =
            sqlx::query_as("SELECT 1 FROM invites WHERE lower(email) = lower($1)")
                .bind(email)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.is_some())
    }

    pub async fn mark_invite_used(&self, email: &str, now: Time) -> Result<()> {
        sqlx::query(
            "UPDATE invites SET used_at = $2 WHERE lower(email) = lower($1) AND used_at IS NULL",
        )
        .bind(email)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    // Audit.

    pub async fn audit(&self, e: AuditEntry<'_>) -> Result<()> {
        sqlx::query(
            "INSERT INTO audit_log (at, actor_kind, actor_id, ip, action, target, detail) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(e.at)
        .bind(e.actor_kind)
        .bind(e.actor_id)
        .bind(e.ip)
        .bind(e.action)
        .bind(e.target)
        .bind(e.detail)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Audit rows with a sequence number above `after`, oldest first.
    pub async fn audit_after(&self, after: i64, limit: i64) -> Result<Vec<AuditRow>> {
        Ok(
            sqlx::query_as("SELECT * FROM audit_log WHERE id > $1 ORDER BY id LIMIT $2")
                .bind(after)
                .bind(limit)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    pub async fn audit_rows(&self, limit: i64) -> Result<Vec<AuditRow>> {
        Ok(
            sqlx::query_as("SELECT * FROM audit_log ORDER BY id DESC LIMIT $1")
                .bind(limit)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    // Purge.

    /// Deletes the documents and tokens of accounts deleted more than the grace period
    /// ago, sessions past their absolute expiry, images no document uses, and audit rows
    /// older than the retention period.
    pub async fn purge(&self, now: Time, session_max_age: Duration) -> Result<PurgeReport> {
        let cutoff = now - Duration::days(DELETION_GRACE_DAYS);
        let documents = sqlx::query(
            "DELETE FROM documents WHERE owner_id IN \
             (SELECT id FROM users WHERE deleted_at IS NOT NULL AND deleted_at <= $1)",
        )
        .bind(cutoff)
        .execute(&self.pool)
        .await?
        .rows_affected();
        sqlx::query(
            "DELETE FROM tokens WHERE user_id IN \
             (SELECT id FROM users WHERE deleted_at IS NOT NULL AND deleted_at <= $1)",
        )
        .bind(cutoff)
        .execute(&self.pool)
        .await?;
        let images = self.remove_orphan_images().await?;
        let sessions = sqlx::query("DELETE FROM sessions WHERE created_at <= $1")
            .bind(now - session_max_age)
            .execute(&self.pool)
            .await?
            .rows_affected();
        let audit_rows = sqlx::query("DELETE FROM audit_log WHERE at <= $1")
            .bind(now - Duration::days(AUDIT_RETENTION_DAYS))
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(PurgeReport {
            documents,
            images,
            sessions,
            audit_rows,
        })
    }
}

/// Hex SHA-256 of bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut s = String::with_capacity(64);
    for b in digest.iter() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Default data directory layout, for documentation.
pub fn image_path(data_dir: &Path, hash: &str) -> PathBuf {
    data_dir.join("images").join(&hash[..2]).join(hash)
}
