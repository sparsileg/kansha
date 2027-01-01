-- Kansha schema, migration 0033: transaction ids of investment downloads
-- (MIG-208, #109).
--
-- import_fitid: a QFX or OFX investment download's FITID, kept by the
-- import that took the row, so a later download of the same days leaves
-- it out. ofx_key is the broker and account, "BROKERID|ACCTID". txn_id
-- is the register entry the row went to, or was matched to; NULL once
-- that entry is deleted. Rows are written only for rows decided: entered,
-- matched to the register, or used to update an entry. Rolling the
-- import back deletes its rows.
--
-- A FITID is not unique: a row left in one import and taken in another
-- leaves the same id under two batches.

CREATE TABLE import_fitid (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    ofx_key         TEXT    NOT NULL CHECK (length(ofx_key) > 0),
    fitid           TEXT    NOT NULL CHECK (length(fitid) > 0),
    import_batch_id INTEGER NOT NULL REFERENCES import_batch (id),
    txn_id          INTEGER REFERENCES txn (id) ON DELETE SET NULL
) STRICT;

CREATE INDEX import_fitid_key ON import_fitid (ofx_key, fitid);
CREATE INDEX import_fitid_batch ON import_fitid (import_batch_id);
CREATE INDEX import_fitid_txn ON import_fitid (txn_id) WHERE txn_id IS NOT NULL;
