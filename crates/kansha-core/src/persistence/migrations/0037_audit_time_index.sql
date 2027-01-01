-- Kansha schema, migration 0037: the time of the last change (CARD-030,
-- #164), asked at every start, read the whole change history. An index of
-- the times of the changes a person, an import or the scheduler made
-- gives it at once. No table changes.

CREATE INDEX audit_log_changed_at ON audit_log (at) WHERE origin <> 'system';
