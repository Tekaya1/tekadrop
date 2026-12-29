-- Times are milliseconds since 1970, UTC.

CREATE TABLE settings (
    id   INTEGER PRIMARY KEY CHECK (id = 1),
    json TEXT NOT NULL
);

-- Trusted devices. A row is only ever written by a completed pairing.
CREATE TABLE devices (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    os              TEXT NOT NULL,
    color           TEXT NOT NULL,
    public_key      BLOB NOT NULL UNIQUE,
    allow_files     INTEGER NOT NULL DEFAULT 1 CHECK (allow_files IN (0, 1)),
    allow_clipboard INTEGER NOT NULL DEFAULT 0 CHECK (allow_clipboard IN (0, 1)),
    allow_inbox     INTEGER NOT NULL DEFAULT 1 CHECK (allow_inbox IN (0, 1)),
    paired_at       INTEGER NOT NULL,
    last_seen_at    INTEGER
);

CREATE TABLE inbox_items (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL CHECK (kind IN ('note', 'link', 'snippet', 'file')),
    body          TEXT NOT NULL,
    favorite      INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    source_device TEXT REFERENCES devices (id) ON DELETE SET NULL,
    search_text   TEXT NOT NULL,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);
CREATE INDEX inbox_by_date ON inbox_items (created_at DESC);

CREATE TABLE inbox_tags (
    item_id TEXT NOT NULL REFERENCES inbox_items (id) ON DELETE CASCADE,
    tag     TEXT NOT NULL,
    PRIMARY KEY (item_id, tag)
) WITHOUT ROWID;
CREATE INDEX inbox_tags_by_tag ON inbox_tags (tag);

-- `kind` leaves room for images and files later.
CREATE TABLE clipboard_entries (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL CHECK (kind IN ('text', 'image', 'files')),
    body          TEXT NOT NULL,
    content_hash  BLOB NOT NULL UNIQUE,
    pinned        INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    source_device TEXT REFERENCES devices (id) ON DELETE SET NULL,
    search_text   TEXT NOT NULL,
    created_at    INTEGER NOT NULL
);
CREATE INDEX clipboard_by_date ON clipboard_entries (created_at DESC);

-- Names are copied in, so history stays readable after a device is removed.
CREATE TABLE transfers (
    id               TEXT PRIMARY KEY,
    direction        TEXT NOT NULL CHECK (direction IN ('sent', 'received')),
    peer_id          TEXT REFERENCES devices (id) ON DELETE SET NULL,
    source_name      TEXT NOT NULL,
    destination_name TEXT NOT NULL,
    item_name        TEXT NOT NULL,
    file_count       INTEGER NOT NULL CHECK (file_count >= 0),
    total_bytes      INTEGER NOT NULL CHECK (total_bytes >= 0),
    status           TEXT NOT NULL CHECK (status IN ('running', 'paused', 'completed', 'failed', 'cancelled')),
    verification     TEXT NOT NULL CHECK (verification IN ('pending', 'verified', 'mismatch')),
    search_text      TEXT NOT NULL,
    started_at       INTEGER NOT NULL,
    finished_at      INTEGER
);
CREATE INDEX transfers_by_date ON transfers (started_at DESC);
