CREATE TABLE operation_journal (
    operation_id TEXT PRIMARY KEY,
    idempotency_key TEXT NOT NULL UNIQUE,
    plan_id TEXT NOT NULL,
    provider TEXT NOT NULL,
    scope TEXT NOT NULL,
    action TEXT NOT NULL,
    target_key TEXT NOT NULL,
    resource_key TEXT NOT NULL,
    status TEXT NOT NULL,
    phase TEXT NOT NULL,
    cancel_requested INTEGER NOT NULL DEFAULT 0,
    outcome_detail TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE INDEX operation_journal_target ON operation_journal(target_key, status);
CREATE INDEX operation_journal_resource ON operation_journal(resource_key, status);
