-- Validate provenance whenever a supplier bill line is linked to received goods.
-- NULL provenance remains valid for legacy and standalone summary lines.
PRAGMA foreign_keys = ON;

CREATE TRIGGER IF NOT EXISTS trg_supplier_bill_line_provenance_complete
BEFORE INSERT ON supplier_bill_lines
WHEN NEW.purchase_order_line_id IS NOT NULL
  OR NEW.purchase_receipt_line_id IS NOT NULL
  OR NEW.inventory_item_id IS NOT NULL
  OR NEW.invoiced_quantity IS NOT NULL
  OR NEW.unit_cost_minor IS NOT NULL
  OR NEW.base_amount_minor IS NOT NULL
BEGIN
    SELECT RAISE(ABORT,'supplier_bill_line_provenance_incomplete')
    WHERE NEW.purchase_order_line_id IS NULL
       OR NEW.purchase_receipt_line_id IS NULL
       OR NEW.inventory_item_id IS NULL
       OR NEW.invoiced_quantity IS NULL
       OR NEW.unit_cost_minor IS NULL
       OR NEW.base_amount_minor IS NULL;

    SELECT RAISE(ABORT,'supplier_bill_line_source_mismatch')
    WHERE NOT EXISTS (
        SELECT 1
        FROM supplier_bills sb
        JOIN purchase_receipts pr
          ON pr.purchase_order_id = sb.purchase_order_id
         AND pr.status = 'posted'
        JOIN purchase_receipt_lines prl
          ON prl.receipt_id = pr.id
        JOIN purchase_order_lines pol
          ON pol.id = prl.purchase_order_line_id
         AND pol.purchase_order_id = sb.purchase_order_id
        WHERE sb.id = NEW.bill_id
          AND sb.purchase_order_id IS NOT NULL
          AND prl.id = NEW.purchase_receipt_line_id
          AND pol.id = NEW.purchase_order_line_id
          AND pol.inventory_item_id = NEW.inventory_item_id
          AND prl.unit_cost_minor = NEW.unit_cost_minor
          AND NEW.amount_minor = NEW.invoiced_quantity * NEW.unit_cost_minor
    );

    SELECT RAISE(ABORT,'supplier_bill_line_quantity_exceeded')
    WHERE NEW.invoiced_quantity > (
        SELECT prl.received_quantity - COALESCE((
            SELECT SUM(existing.invoiced_quantity)
            FROM supplier_bill_lines existing
            JOIN supplier_bills existing_bill ON existing_bill.id = existing.bill_id
            WHERE existing.purchase_receipt_line_id = prl.id
              AND existing_bill.status <> 'cancelled'
        ),0)
        FROM purchase_receipt_lines prl
        WHERE prl.id = NEW.purchase_receipt_line_id
    );
END;

-- The line is immutable after insertion, but revalidate all provenance when
-- its owning bill transitions into a non-cancelled accounting state.
CREATE TRIGGER IF NOT EXISTS trg_supplier_bill_provenance_on_issue
BEFORE UPDATE OF status ON supplier_bills
WHEN OLD.status = 'cancelled' AND NEW.status <> 'cancelled'
BEGIN
    SELECT RAISE(ABORT,'supplier_bill_line_source_mismatch')
    WHERE EXISTS (
        SELECT 1
        FROM supplier_bill_lines sbl
        WHERE sbl.bill_id = NEW.id
          AND sbl.purchase_receipt_line_id IS NOT NULL
          AND NOT EXISTS (
              SELECT 1
              FROM purchase_receipt_lines prl
              JOIN purchase_receipts pr ON pr.id = prl.receipt_id
              JOIN purchase_order_lines pol ON pol.id = prl.purchase_order_line_id
              WHERE prl.id = sbl.purchase_receipt_line_id
                AND pr.status = 'posted'
                AND pr.purchase_order_id = NEW.purchase_order_id
                AND pol.id = sbl.purchase_order_line_id
                AND pol.purchase_order_id = NEW.purchase_order_id
                AND pol.inventory_item_id = sbl.inventory_item_id
                AND prl.unit_cost_minor = sbl.unit_cost_minor
          )
    );
END;

UPDATE app_info SET schema_version = 17 WHERE id = 1;
