-- Phase 6: allow auditable allocation of previously received customer credit.
DROP TRIGGER IF EXISTS trg_payment_allocation_insert_draft;
CREATE TRIGGER IF NOT EXISTS trg_payment_allocation_insert_allowed
BEFORE INSERT ON payment_allocations
WHEN (SELECT status FROM payments WHERE id=NEW.payment_id) NOT IN ('draft','posted')
BEGIN SELECT RAISE(ABORT,'payment_not_allocatable'); END;

CREATE TRIGGER IF NOT EXISTS trg_supplier_payment_immutable_update BEFORE UPDATE ON supplier_payments
BEGIN SELECT RAISE(ABORT,'supplier_payments_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_payment_immutable_delete BEFORE DELETE ON supplier_payments
BEGIN SELECT RAISE(ABORT,'supplier_payments_are_retained'); END;

UPDATE app_info SET schema_version=11 WHERE id=1;
