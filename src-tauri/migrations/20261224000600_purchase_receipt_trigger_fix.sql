-- Qualify the joined purchase-order status column to avoid ambiguity with receipt status.
DROP TRIGGER IF EXISTS trg_purchase_receipt_lines_insert_draft;
CREATE TRIGGER trg_purchase_receipt_lines_insert_draft
BEFORE INSERT ON purchase_receipt_lines
WHEN (SELECT status FROM purchase_receipts WHERE id = NEW.receipt_id) <> 'draft'
  OR (SELECT po.status
      FROM purchase_orders po
      JOIN purchase_receipts pr ON pr.purchase_order_id = po.id
      WHERE pr.id = NEW.receipt_id) NOT IN ('ordered', 'partially_received')
  OR NOT EXISTS (
      SELECT 1
      FROM purchase_order_lines pol
      JOIN purchase_receipts pr ON pr.purchase_order_id = pol.purchase_order_id
      WHERE pr.id = NEW.receipt_id
        AND pol.id = NEW.purchase_order_line_id
        AND pol.received_quantity + NEW.received_quantity <= pol.ordered_quantity
  )
BEGIN
    SELECT RAISE(ABORT, 'invalid_purchase_receipt_line');
END;

UPDATE app_info SET schema_version = 9 WHERE id = 1;
