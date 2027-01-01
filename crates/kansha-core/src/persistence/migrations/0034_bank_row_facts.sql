-- Kansha schema, migration 0034: a card download's row is recognized by
-- its date, amount and name, not the bank's id (MIG-207, #118).
--
-- 1. pending_entry gains bank_date and bank_amount: the row's date and
--    TRNAMT (ledger sign) as the bank gave them, apart from txn_date and
--    amount, which can be edited in review. Rows received before take
--    the entry's own. NULL for entries from the command line or files.
-- 2. A row matched to a register entry before 0032 gets its bank_name:
--    its payee is the bank's, never renamed or edited.
-- 3. One bank id may name two charges: some banks number the rows of
--    each file anew. The unique index on (ofx_key, fitid) goes.

ALTER TABLE pending_entry ADD COLUMN bank_date TEXT
    CHECK (bank_date IS NULL OR bank_date IS date(bank_date));
ALTER TABLE pending_entry ADD COLUMN bank_amount INTEGER;

UPDATE pending_entry SET bank_date = txn_date, bank_amount = -amount
    WHERE ofx_key IS NOT NULL;
UPDATE pending_entry SET bank_name = payee
    WHERE ofx_key IS NOT NULL AND bank_name IS NULL AND match_account_id IS NOT NULL;

DROP INDEX pending_entry_fitid;
CREATE INDEX pending_entry_bank_date ON pending_entry (bank_date) WHERE bank_date IS NOT NULL;
