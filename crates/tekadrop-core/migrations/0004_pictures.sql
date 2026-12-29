-- Pictures in the clipboard list. `body` of the entry says how large they are.
CREATE TABLE clipboard_pictures (
    entry_id TEXT PRIMARY KEY REFERENCES clipboard_entries (id) ON DELETE CASCADE,
    png      BLOB NOT NULL,
    preview  TEXT NOT NULL
);
