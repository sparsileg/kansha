-- Kansha schema, migration 0029: bank and card downloads into review
-- (MIG-207, CLI-040).
--
-- 1. entry_file is rebuilt: source accepts 'ofx', and import_batch_id
--    ties an OFX or QFX download to its import (MIG-080), so rolling
--    the import back finds its entries. Only an 'ofx' file has one.
-- 2. pending_entry gains ofx_key (the bank and account id, as the
--    download names them) and fitid (the bank's id of the row). One
--    entry per bank row: a row downloaded again is skipped, whether
--    its entry is pending, approved, or rejected. category_name ''
--    is a category not chosen yet (a download's rows come without
--    one); NULL is still a split.
--
-- pending_entry references entry_file, so this migration runs with
-- foreign keys off; the runner checks every reference before it
-- commits. The account a download's account goes to is remembered in
-- settings, as the Vanguard import's choices are.

CREATE TABLE entry_file_new (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    file_name       TEXT    NOT NULL,
    sha256          TEXT    NOT NULL CHECK (length(sha256) = 64),
    sender          TEXT    NOT NULL DEFAULT '',
    source          TEXT    NOT NULL CHECK (source IN ('cli', 'file', 'ofx')),
    received_at     TEXT    NOT NULL
        CHECK (received_at IS strftime('%Y-%m-%dT%H:%M:%SZ', received_at)),
    archive_path    TEXT,
    entry_count     INTEGER NOT NULL CHECK (entry_count >= 0),
    import_batch_id INTEGER REFERENCES import_batch (id),
    CHECK ((source = 'ofx') = (import_batch_id IS NOT NULL))
) STRICT;

INSERT INTO entry_file_new (id, file_name, sha256, sender, source, received_at, archive_path,
        entry_count)
    SELECT id, file_name, sha256, sender, source, received_at, archive_path, entry_count
    FROM entry_file;

DROP TABLE entry_file;
ALTER TABLE entry_file_new RENAME TO entry_file;

CREATE INDEX entry_file_batch ON entry_file (import_batch_id) WHERE import_batch_id IS NOT NULL;

ALTER TABLE pending_entry ADD COLUMN ofx_key TEXT;
ALTER TABLE pending_entry ADD COLUMN fitid TEXT;

CREATE UNIQUE INDEX pending_entry_fitid ON pending_entry (ofx_key, fitid) WHERE fitid IS NOT NULL;
