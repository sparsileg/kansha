-- Kansha schema, migration 0032: payee renaming rules for card download
-- rows (MIG-207, #110).
--
-- 1. payee_rule: bank text -> payee. A rule matches a download row's
--    name when it contains the pattern, or starts with it, case
--    ignored; the oldest rule that matches wins (by id). A pattern is
--    used once per kind, in any case. The payee is referenced, so a
--    payee with a rule is in use: it is not deleted, and a merge moves
--    the rule.
-- 2. pending_entry gains bank_name: a download row's name as the bank
--    spelled it, kept when a rule renamed the payee. NULL for rows
--    received before this migration and for entries from the command
--    line or files.
-- 3. audit_log accepts the entity 'payee_rule'. The table is rebuilt for
--    the CHECK, with its indexes and append-only triggers.
--
-- No table references audit_log, so foreign keys stay on.

CREATE TABLE payee_rule (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    match_kind TEXT    NOT NULL CHECK (match_kind IN ('contains', 'starts_with')),
    pattern    TEXT    NOT NULL COLLATE NOCASE
        CHECK (length(trim(pattern)) > 0 AND pattern = trim(pattern)),
    payee_id   INTEGER NOT NULL REFERENCES payee (id),
    created_at TEXT    NOT NULL
        CHECK (created_at IS strftime('%Y-%m-%dT%H:%M:%SZ', created_at)),
    UNIQUE (match_kind, pattern)
) STRICT;

CREATE INDEX payee_rule_payee ON payee_rule (payee_id);

ALTER TABLE pending_entry ADD COLUMN bank_name TEXT;

CREATE TABLE audit_log_new (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    at              TEXT    NOT NULL CHECK (at IS strftime('%Y-%m-%dT%H:%M:%SZ', at)),
    entity          TEXT    NOT NULL CHECK (entity IN (
        'account', 'category', 'payee', 'tag', 'txn', 'security', 'price',
        'lot', 'schedule', 'reconciliation', 'import_batch', 'saved_report',
        'report_folder', 'insight', 'spending_card', 'pending_entry', 'loan', 'budget',
        'payee_rule')),
    entity_id       INTEGER NOT NULL,
    action          TEXT    NOT NULL CHECK (action IN (
        'create', 'update', 'void', 'delete', 'merge', 'close', 'reopen', 'rollback')),
    before_json     TEXT    CHECK (before_json IS NULL OR json_valid(before_json)),
    after_json      TEXT    CHECK (after_json IS NULL OR json_valid(after_json)),
    origin          TEXT    NOT NULL CHECK (origin IN ('ui', 'import', 'scheduler', 'system')),
    import_batch_id INTEGER REFERENCES import_batch (id),
    CHECK (action <> 'create' OR (before_json IS NULL AND after_json IS NOT NULL)),
    CHECK (action <> 'delete' OR (before_json IS NOT NULL AND after_json IS NULL)),
    CHECK (action IN ('create', 'delete') OR (before_json IS NOT NULL AND after_json IS NOT NULL)),
    CHECK ((origin = 'import') = (import_batch_id IS NOT NULL))
) STRICT;

INSERT INTO audit_log_new (id, at, entity, entity_id, action, before_json, after_json, origin,
        import_batch_id)
    SELECT id, at, entity, entity_id, action, before_json, after_json, origin, import_batch_id
    FROM audit_log;

DROP TABLE audit_log;
ALTER TABLE audit_log_new RENAME TO audit_log;

CREATE INDEX audit_log_entity ON audit_log (entity, entity_id, id);
CREATE INDEX audit_log_import_batch ON audit_log (import_batch_id) WHERE import_batch_id IS NOT NULL;

CREATE TRIGGER audit_log_no_update BEFORE UPDATE ON audit_log
BEGIN
    SELECT RAISE(ABORT, 'audit_log is append-only');
END;

CREATE TRIGGER audit_log_no_delete BEFORE DELETE ON audit_log
BEGIN
    SELECT RAISE(ABORT, 'audit_log is append-only');
END;
