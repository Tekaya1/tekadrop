-- The transfer that brought a file; "show in folder" goes through it.
ALTER TABLE inbox_items ADD COLUMN transfer_id TEXT REFERENCES transfers (id) ON DELETE SET NULL;

-- Copies on their way to other devices. They wait until the device connects.
CREATE TABLE inbox_deliveries (
    item_id    TEXT NOT NULL REFERENCES inbox_items (id) ON DELETE CASCADE,
    device_id  TEXT NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    state      TEXT NOT NULL CHECK (state IN ('waiting', 'delivered', 'refused')),
    created_at INTEGER NOT NULL,
    PRIMARY KEY (item_id, device_id)
) WITHOUT ROWID;
CREATE INDEX deliveries_waiting ON inbox_deliveries (device_id) WHERE state = 'waiting';
