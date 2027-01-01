-- Migration 0039 — a fingerprint of each migration, so that a book opened
-- by a build with a draft of one is found (INT-030, #169).
--
-- SHA-256 of the migration's SQL, in hex. Empty for a migration applied
-- before this one: nothing is known of those, and nothing is compared.
ALTER TABLE schema_version ADD COLUMN fingerprint TEXT
    CHECK (length(fingerprint) = 64);
