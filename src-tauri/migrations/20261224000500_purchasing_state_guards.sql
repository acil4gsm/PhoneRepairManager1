-- Enforce valid lifecycle transitions at the database boundary.
CREATE TRIGGER IF NOT EXISTS trg_purchase_order_status_transition
BEFORE UPDATE OF status ON purchase_orders
WHEN NOT (
    (OLD.status = 'draft' AND NEW.status IN ('draft', 'ordered', 'cancelled'))
    OR (OLD.status = 'ordered' AND NEW.status IN ('ordered', 'partially_received', 'received', 'cancelled'))
    OR (OLD.status = 'partially_received' AND NEW.status IN ('partially_received', 'received', 'cancelled'))
)
BEGIN
    SELECT RAISE(ABORT, 'invalid_purchase_order_status_transition');
END;

CREATE TRIGGER IF NOT EXISTS trg_purchase_receipt_status_transition
BEFORE UPDATE OF status ON purchase_receipts
WHEN NOT (OLD.status = 'draft' AND NEW.status IN ('draft', 'posted', 'cancelled'))
BEGIN
    SELECT RAISE(ABORT, 'invalid_purchase_receipt_status_transition');
END;

CREATE TRIGGER IF NOT EXISTS trg_supplier_return_status_transition
BEFORE UPDATE OF status ON supplier_returns
WHEN NOT (OLD.status = 'draft' AND NEW.status IN ('draft', 'posted', 'cancelled'))
BEGIN
    SELECT RAISE(ABORT, 'invalid_supplier_return_status_transition');
END;

-- Once an order is submitted, its header terms are frozen; only its lifecycle metadata changes.
CREATE TRIGGER IF NOT EXISTS trg_purchase_order_header_terms_locked
BEFORE UPDATE ON purchase_orders
WHEN OLD.status IN ('ordered', 'partially_received', 'received', 'cancelled')
 AND (
    OLD.po_number <> NEW.po_number
    OR OLD.supplier_id <> NEW.supplier_id
    OR COALESCE(OLD.notes, '') <> COALESCE(NEW.notes, '')
    OR COALESCE(OLD.created_by_user_id, '') <> COALESCE(NEW.created_by_user_id, '')
 )
BEGIN
    SELECT RAISE(ABORT, 'submitted_purchase_order_terms_are_locked');
END;

UPDATE app_info SET schema_version = 8 WHERE id = 1;
