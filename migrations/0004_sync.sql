-- Real-time sync (docs/specs/08-collaboration-and-server.md, "Sync protocol contract",
-- "Persistence"; "Version history").

-- Versions gain how they were made. Versions saved before sync are `create` (version 1)
-- or `save`; `log_seq` and `vv` stay null for them (the state of a version without a
-- `log_seq` is its text).
ALTER TABLE document_versions
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'save'
        CHECK (kind IN ('create', 'save', 'restore', 'auto')),
    ADD COLUMN name TEXT,
    ADD COLUMN restored_from BIGINT,
    ADD COLUMN log_seq BIGINT,
    ADD COLUMN vv BYTEA,
    ADD COLUMN authors JSONB NOT NULL DEFAULT '[]'::jsonb;
UPDATE document_versions SET kind = 'create' WHERE version = 1;

-- Per document: the latest snapshot of the CRDT state and the log position it
-- includes. `trimmed_vv` is set once history was trimmed (a shallow snapshot): a
-- client presenting an older version vector is reset.
CREATE TABLE doc_states (
    document_id TEXT PRIMARY KEY REFERENCES documents (id) ON DELETE CASCADE,
    snapshot    BYTEA NOT NULL,
    log_seq     BIGINT NOT NULL,
    vv          BYTEA NOT NULL,
    trimmed     BOOLEAN NOT NULL DEFAULT FALSE,
    trimmed_vv  BYTEA,
    schema      INTEGER NOT NULL,
    updated_at  TIMESTAMPTZ NOT NULL
);

-- Accepted updates after the snapshot, in order. Committed before the update is
-- acknowledged or broadcast.
CREATE TABLE doc_updates (
    document_id TEXT NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    log_seq     BIGINT NOT NULL,
    bytes       BYTEA NOT NULL,
    -- The Loro peer id, a u64 stored as its two's-complement BIGINT.
    peer        BIGINT NOT NULL,
    user_id     TEXT,
    token_id    TEXT,
    received_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (document_id, log_seq)
);

-- Peers the server issued per document, with the principal they write for. Anonymous
-- connections never get one.
CREATE TABLE doc_peers (
    document_id TEXT NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    peer        BIGINT NOT NULL,
    user_id     TEXT,
    token_id    TEXT,
    issued_as   TEXT NOT NULL CHECK (issued_as IN ('sync', 'save', 'restore', 'import', 'migrate')),
    issued_at   TIMESTAMPTZ NOT NULL,
    retired     BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (document_id, peer)
);
