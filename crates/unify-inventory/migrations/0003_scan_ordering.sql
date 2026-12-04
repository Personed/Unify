ALTER TABLE inventory_sources
ADD COLUMN scan_sequence INTEGER NOT NULL DEFAULT 0 CHECK (scan_sequence >= 0);

CREATE TABLE inventory_scan_state (
    id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
    next_sequence INTEGER NOT NULL CHECK (next_sequence > 0)
) STRICT;

INSERT INTO inventory_scan_state (id, next_sequence) VALUES (1, 1);
