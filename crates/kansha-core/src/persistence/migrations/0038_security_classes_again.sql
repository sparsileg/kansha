-- Kansha schema, migration 0038: a book opened with a development build
-- while 0024 and 0025 were being written has their draft list of asset
-- classes, without US small/mid cap, Emerging markets, TIPS, and Municipal
-- bonds (SEC-010, #168). Both tables are built again as 0024 and 0025
-- define them, with the same rows; the draft list is part of the full
-- one, so every row fits. Any other book ends up as it was.
--
-- Other tables reference security, so this migration runs with foreign
-- keys off; the runner checks every reference before it commits.

CREATE TABLE security_new (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    name               TEXT    NOT NULL CHECK (length(trim(name)) > 0),
    ticker             TEXT    COLLATE NOCASE UNIQUE,   -- NULL allowed (CDs, some bonds)
    type               TEXT    NOT NULL CHECK (type IN (
        'stock', 'etf', 'mutual_fund', 'bond', 'money_market', 'cd',
        'other')),
    asset_class        TEXT    NOT NULL CHECK (asset_class IN (
        'us_equity', 'us_small_mid', 'intl_equity', 'emerging',
        'bond_short', 'bond_intermediate', 'bond_long', 'bond_intl',
        'bond_tips', 'bond_muni', 'cash', 'real_estate', 'commodity', 'other')),
    cusip              TEXT    CHECK (cusip IS NULL OR length(cusip) = 9),   -- SEC-020
    default_lot_method TEXT    CHECK (default_lot_method IN (
        'fifo', 'specific', 'average', 'hifo', 'min_tax')),                  -- SEC-030
    hidden             INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
    notes              TEXT    NOT NULL DEFAULT '',
    created_at         TEXT    NOT NULL
        CHECK (created_at IS strftime('%Y-%m-%dT%H:%M:%SZ', created_at))
) STRICT;

INSERT INTO security_new (id, name, ticker, type, asset_class, cusip, default_lot_method,
        hidden, notes, created_at)
    SELECT id, name, ticker, type, asset_class, cusip, default_lot_method,
        hidden, notes, created_at
    FROM security;

-- The highest id ever given, so a deleted security's is not given again.
DELETE FROM sqlite_sequence WHERE name = 'security_new';
INSERT INTO sqlite_sequence (name, seq)
    SELECT 'security_new', seq FROM sqlite_sequence WHERE name = 'security';

DROP TABLE security;
ALTER TABLE security_new RENAME TO security;

CREATE TABLE security_class_mix_new (
    security_id INTEGER NOT NULL REFERENCES security (id),
    asset_class TEXT    NOT NULL CHECK (asset_class IN (
        'us_equity', 'us_small_mid', 'intl_equity', 'emerging',
        'bond_short', 'bond_intermediate', 'bond_long', 'bond_intl',
        'bond_tips', 'bond_muni', 'cash', 'real_estate', 'commodity', 'other')),
    percent     INTEGER NOT NULL CHECK (percent > 0 AND percent < 100000000
        AND percent % 10000 = 0),
    PRIMARY KEY (security_id, asset_class)
) STRICT, WITHOUT ROWID;

INSERT INTO security_class_mix_new (security_id, asset_class, percent)
    SELECT security_id, asset_class, percent FROM security_class_mix;

DROP TABLE security_class_mix;
ALTER TABLE security_class_mix_new RENAME TO security_class_mix;
