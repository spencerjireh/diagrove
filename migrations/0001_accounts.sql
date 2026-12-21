-- Accounts, documents and sharing (docs/specs/08-collaboration-and-server.md, "Storage").
-- Times are written by the server from its own clock, never by now(), so that a test
-- clock moves them together.

CREATE TABLE users (
    id          TEXT PRIMARY KEY,
    email       TEXT NOT NULL,
    name        TEXT NOT NULL DEFAULT '',
    avatar_url  TEXT,
    admin       BOOLEAN NOT NULL DEFAULT FALSE,
    created_at  TIMESTAMPTZ NOT NULL,
    disabled_at TIMESTAMPTZ,
    -- Set when the user deletes the account; owned documents are purged 30 days later.
    deleted_at  TIMESTAMPTZ
);
CREATE UNIQUE INDEX users_email ON users (lower(email));

CREATE TABLE identities (
    id             TEXT PRIMARY KEY,
    user_id        TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    provider       TEXT NOT NULL,
    subject        TEXT NOT NULL,
    email          TEXT,
    email_verified BOOLEAN NOT NULL DEFAULT FALSE,
    created_at     TIMESTAMPTZ NOT NULL,
    UNIQUE (provider, subject)
);
CREATE INDEX identities_user ON identities (user_id);

-- The session id itself is never stored, only its SHA-256.
CREATE TABLE sessions (
    id_hash      TEXT PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    csrf         TEXT NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL,
    ip           TEXT,
    user_agent   TEXT
);
CREATE INDEX sessions_user ON sessions (user_id);

CREATE TABLE documents (
    id              TEXT PRIMARY KEY,
    owner_id        TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title           TEXT NOT NULL,
    current_version BIGINT NOT NULL,
    size            BIGINT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL,
    deleted_at      TIMESTAMPTZ
);
CREATE INDEX documents_owner ON documents (owner_id);

CREATE TABLE document_versions (
    document_id TEXT NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    version     BIGINT NOT NULL,
    content     TEXT NOT NULL,
    size        BIGINT NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL,
    author_id   TEXT REFERENCES users (id) ON DELETE SET NULL,
    -- Set when the save was made with an agent token (09, "Tokens").
    token_id    TEXT,
    PRIMARY KEY (document_id, version)
);

-- A grant to a user, or to an email without an account (pending: user_id is null).
CREATE TABLE grants (
    id          TEXT PRIMARY KEY,
    document_id TEXT NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    user_id     TEXT REFERENCES users (id) ON DELETE CASCADE,
    email       TEXT NOT NULL,
    role        TEXT NOT NULL CHECK (role IN ('editor', 'commenter', 'viewer')),
    created_at  TIMESTAMPTZ NOT NULL
);
CREATE UNIQUE INDEX grants_document_email ON grants (document_id, lower(email));
CREATE INDEX grants_user ON grants (user_id);
CREATE INDEX grants_pending_email ON grants (lower(email)) WHERE user_id IS NULL;

CREATE TABLE links (
    id          TEXT PRIMARY KEY,
    document_id TEXT NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('editor', 'viewer')),
    created_at  TIMESTAMPTZ NOT NULL,
    expires_at  TIMESTAMPTZ,
    revoked_at  TIMESTAMPTZ
);
CREATE INDEX links_document ON links (document_id);

-- Agent tokens: only the SHA-256 of the token and its last four characters.
CREATE TABLE tokens (
    id           TEXT PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    hash         TEXT NOT NULL UNIQUE,
    last4        TEXT NOT NULL,
    scope        TEXT NOT NULL CHECK (scope IN ('read', 'edit')),
    documents    TEXT[],
    created_at   TIMESTAMPTZ NOT NULL,
    last_used_at TIMESTAMPTZ,
    expires_at   TIMESTAMPTZ,
    revoked_at   TIMESTAMPTZ
);
CREATE INDEX tokens_user ON tokens (user_id);

-- Images are stored content-addressed on disk; these rows say which documents use them.
CREATE TABLE images (
    hash       TEXT PRIMARY KEY,
    size       BIGINT NOT NULL,
    mime       TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE document_images (
    document_id TEXT NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    hash        TEXT NOT NULL REFERENCES images (hash),
    PRIMARY KEY (document_id, hash)
);
CREATE INDEX document_images_hash ON document_images (hash);

-- Quotas used: computed from the documents and images a user owns, so it cannot drift.
CREATE VIEW quotas_used AS
SELECT u.id AS user_id,
       (SELECT count(*) FROM documents d
         WHERE d.owner_id = u.id AND d.deleted_at IS NULL) AS documents,
       (SELECT coalesce(sum(d.size), 0) FROM documents d
         WHERE d.owner_id = u.id AND d.deleted_at IS NULL)
     + (SELECT coalesce(sum(i.size), 0) FROM images i
         WHERE i.hash IN (SELECT di.hash FROM document_images di
                            JOIN documents d ON d.id = di.document_id
                           WHERE d.owner_id = u.id AND d.deleted_at IS NULL)) AS bytes
  FROM users u;

CREATE TABLE blocked_domains (
    domain     TEXT PRIMARY KEY,
    created_at TIMESTAMPTZ NOT NULL
);

-- Admin changes made in the app; they take precedence over the environment.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value JSONB NOT NULL
);

CREATE TABLE audit_log (
    id         BIGSERIAL PRIMARY KEY,
    at         TIMESTAMPTZ NOT NULL,
    actor_kind TEXT NOT NULL CHECK (actor_kind IN ('user', 'token', 'anonymous', 'system')),
    actor_id   TEXT,
    ip         TEXT,
    action     TEXT NOT NULL,
    target     TEXT,
    detail     JSONB NOT NULL DEFAULT '{}'::jsonb
);
CREATE INDEX audit_log_at ON audit_log (at);
