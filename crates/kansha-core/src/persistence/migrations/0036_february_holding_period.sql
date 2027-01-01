-- Kansha schema, migration 0036: the holding period of shares bought on
-- 28 February (LOT-040, #158). A purchase on the last day of a month is
-- long-term from the first day of that month's following month a year
-- later, so a sale on 29 February of the next year is short-term; it was
-- stored as long-term. No table changes.

UPDATE lot_disposal SET term = 'short'
WHERE kind = 'sale' AND term = 'long' AND EXISTS (
    SELECT 1 FROM txn t, lot l
    WHERE t.id = lot_disposal.txn_id AND l.id = lot_disposal.lot_id
      AND substr(t.txn_date, 6) = '02-29'
      AND l.acquired_date = (substr(t.txn_date, 1, 4) - 1) || '-02-28');
