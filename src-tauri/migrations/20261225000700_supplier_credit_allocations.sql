-- Track supplier-credit balances applied to later supplier bills.
-- The source asset is derived from the posted credit-note journal, never from UI input.
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS supplier_credit_allocations (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
    operation_uuid TEXT NOT NULL UNIQUE CHECK(length(operation_uuid) BETWEEN 16 AND 80),
    supplier_credit_note_id TEXT NOT NULL REFERENCES supplier_credit_notes(id) ON DELETE RESTRICT,
    supplier_bill_id TEXT NOT NULL REFERENCES supplier_bills(id) ON DELETE RESTRICT,
    amount_base_minor INTEGER NOT NULL CHECK(amount_base_minor > 0),
    created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS ix_supplier_credit_allocations_note
    ON supplier_credit_allocations(supplier_credit_note_id, created_at_utc);
CREATE INDEX IF NOT EXISTS ix_supplier_credit_allocations_bill
    ON supplier_credit_allocations(supplier_bill_id, created_at_utc);

CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_allocation_source_guard
BEFORE INSERT ON supplier_credit_allocations
BEGIN
    SELECT RAISE(ABORT,'supplier_credit_note_not_posted')
    WHERE NOT EXISTS (
        SELECT 1 FROM supplier_credit_notes n
        WHERE n.id=NEW.supplier_credit_note_id AND n.status='posted'
    );
    SELECT RAISE(ABORT,'supplier_credit_allocation_supplier_mismatch')
    WHERE (SELECT supplier_id FROM supplier_credit_notes WHERE id=NEW.supplier_credit_note_id)
       IS NOT (SELECT supplier_id FROM supplier_bills WHERE id=NEW.supplier_bill_id);
    SELECT RAISE(ABORT,'supplier_credit_allocation_bill_not_open')
    WHERE (SELECT status FROM supplier_bills WHERE id=NEW.supplier_bill_id)
       NOT IN ('issued','partially_paid','paid');
END;

CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_allocation_no_update
BEFORE UPDATE ON supplier_credit_allocations
BEGIN SELECT RAISE(ABORT,'supplier_credit_allocations_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_allocation_no_delete
BEFORE DELETE ON supplier_credit_allocations
BEGIN SELECT RAISE(ABORT,'supplier_credit_allocations_are_retained'); END;

UPDATE app_info SET schema_version=20 WHERE id=1;
