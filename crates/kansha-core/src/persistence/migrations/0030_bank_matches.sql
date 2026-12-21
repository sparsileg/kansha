-- Kansha schema, migration 0030: download rows matched to register
-- entries typed by hand (MIG-207, #107).
--
-- A matched row is kept as an approved pending_entry whose txn_id is
-- the transaction it matched, so its FITID is received once, like any
-- other row of a download. match_account_id is the card account whose
-- posting the match marked cleared; match_cleared is that posting's
-- cleared status before, which rolling the import back puts back. A
-- row approved from review has neither.

ALTER TABLE pending_entry ADD COLUMN match_account_id INTEGER REFERENCES account (id);
ALTER TABLE pending_entry ADD COLUMN match_cleared TEXT
    CHECK (match_cleared IS NULL OR (match_cleared IN ('unmarked', 'cleared')
        AND match_account_id IS NOT NULL AND fitid IS NOT NULL AND status = 'approved'));
