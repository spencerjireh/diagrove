-- Admin invites (08, "Signup"): an invited verified email may sign up in invite mode.
CREATE TABLE invites (
    id         TEXT PRIMARY KEY,
    email      TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    created_by TEXT REFERENCES users (id) ON DELETE SET NULL,
    used_at    TIMESTAMPTZ
);
CREATE UNIQUE INDEX invites_email ON invites (lower(email));
