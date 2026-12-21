-- Kansha schema, migration 0031: a download row matched to a register
-- entry whose amount was changed to the bank's (MIG-207, #107).
--
-- match_amount_was is the entry's posting to the card account before
-- the change (ledger sign); rolling the import back puts it back. NULL
-- for a match that changed no amount.

ALTER TABLE pending_entry ADD COLUMN match_amount_was INTEGER
    CHECK (match_amount_was IS NULL OR match_cleared IS NOT NULL);
