-- `name` is what the device calls itself; `local_name` is what the person
-- calls it here.
ALTER TABLE devices ADD COLUMN local_name TEXT;
ALTER TABLE devices ADD COLUMN auto_accept INTEGER NOT NULL DEFAULT 0 CHECK (auto_accept IN (0, 1));
ALTER TABLE devices ADD COLUMN paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0, 1));
ALTER TABLE devices ADD COLUMN last_address TEXT;

-- How many files and folders were chosen; `item_name` is the first of them.
ALTER TABLE transfers ADD COLUMN root_count INTEGER NOT NULL DEFAULT 1;
ALTER TABLE transfers ADD COLUMN error TEXT;
-- Where received files are. Never sent to the interface.
ALTER TABLE transfers ADD COLUMN folder TEXT;
