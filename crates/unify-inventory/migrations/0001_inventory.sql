CREATE TABLE inventory_installations (
    installation_key TEXT PRIMARY KEY NOT NULL,
    source_key TEXT NOT NULL,
    app_id TEXT NOT NULL,
    application TEXT NOT NULL,
    installation TEXT NOT NULL,
    last_seen INTEGER NOT NULL CHECK (last_seen >= 0)
) STRICT;

CREATE INDEX inventory_installations_app ON inventory_installations(app_id);
CREATE INDEX inventory_installations_source ON inventory_installations(source_key);

CREATE TABLE inventory_sources (
    source_key TEXT PRIMARY KEY NOT NULL,
    last_success INTEGER NOT NULL CHECK (last_success >= 0)
) STRICT;
