-- Kansha schema, migration 0035: checking and savings downloads
-- (MIG-207, #131).
--
-- 1. check_num: the check number a bank gave a row, kept for the
--    transaction approved from it. Empty when it gave none.
-- 2. bank_account_id: the account whose register the row now stands
--    in, set when it is matched or approved. A transfer is in two
--    registers, so it can hold a row of each account's download; until
--    now one row of either stood for both. Rows decided before take the
--    account they matched, else the one named in the entry; one whose
--    account was renamed since stays NULL and keeps the old rule.

ALTER TABLE pending_entry ADD COLUMN check_num TEXT NOT NULL DEFAULT '';
ALTER TABLE pending_entry ADD COLUMN bank_account_id INTEGER
    REFERENCES account (id) ON DELETE SET NULL;

UPDATE pending_entry SET bank_account_id = coalesce(match_account_id,
        (SELECT a.id FROM account a WHERE a.name = pending_entry.account_name COLLATE NOCASE))
    WHERE status = 'approved' AND fitid IS NOT NULL;
