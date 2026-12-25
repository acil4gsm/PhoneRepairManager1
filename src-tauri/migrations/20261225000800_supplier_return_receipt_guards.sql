-- New supplier returns must be tied to exact posted receipt lines and only unbilled quantities.
-- Existing legacy return rows are retained without fabricated provenance.
PRAGMA foreign_keys = ON;

CREATE TRIGGER IF NOT EXISTS trg_supplier_return_line_source_guard
BEFORE INSERT ON supplier_return_lines
BEGIN
    SELECT RAISE(ABORT,'supplier_return_source_required')
    WHERE NEW.purchase_order_line_id IS NULL
       OR NEW.purchase_receipt_line_id IS NULL
       OR NEW.supplier_bill_line_id IS NOT NULL;

    SELECT RAISE(ABORT,'supplier_return_source_mismatch')
    WHERE NOT EXISTS (
        SELECT 1
        FROM supplier_returns sr
        JOIN purchase_receipt_lines prl
          ON prl.id=NEW.purchase_receipt_line_id
        JOIN purchase_receipts pr
          ON pr.id=prl.receipt_id AND pr.status='posted'
        JOIN purchase_orders po
          ON po.id=pr.purchase_order_id
        JOIN purchase_order_lines pol
          ON pol.id=prl.purchase_order_line_id
        WHERE sr.id=NEW.supplier_return_id
          AND po.supplier_id=sr.supplier_id
          AND pol.id=NEW.purchase_order_line_id
          AND pol.inventory_item_id=NEW.inventory_item_id
          AND prl.unit_cost_minor=NEW.unit_cost_minor
    );

    SELECT RAISE(ABORT,'supplier_return_unbilled_quantity_exceeded')
    WHERE NEW.returned_quantity > (
        SELECT prl.received_quantity
          - COALESCE((
              SELECT SUM(sbl.invoiced_quantity)
              FROM supplier_bill_lines sbl
              JOIN supplier_bills sb ON sb.id=sbl.bill_id
              WHERE sbl.purchase_receipt_line_id=prl.id
                AND sb.status<>'cancelled'
            ),0)
          - COALESCE((
              SELECT SUM(existing.returned_quantity)
              FROM supplier_return_lines existing
              JOIN supplier_returns existing_header
                ON existing_header.id=existing.supplier_return_id
              WHERE existing.purchase_receipt_line_id=prl.id
                AND existing_header.status='posted'
            ),0)
          - COALESCE((
              SELECT SUM(legacy.returned_quantity)
              FROM supplier_return_lines legacy
              JOIN supplier_returns legacy_header
                ON legacy_header.id=legacy.supplier_return_id
              WHERE legacy_header.supplier_id=(
                    SELECT supplier_id FROM supplier_returns WHERE id=NEW.supplier_return_id
                )
                AND legacy.inventory_item_id=NEW.inventory_item_id
                AND legacy.purchase_receipt_line_id IS NULL
                AND legacy_header.status='posted'
            ),0)
        FROM purchase_receipt_lines prl
        WHERE prl.id=NEW.purchase_receipt_line_id
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_supplier_return_line_source_immutable
BEFORE UPDATE ON supplier_return_lines
BEGIN SELECT RAISE(ABORT,'supplier_return_lines_are_immutable'); END;

CREATE TRIGGER IF NOT EXISTS trg_supplier_return_post_source_guard
BEFORE UPDATE OF status ON supplier_returns
WHEN OLD.status='draft' AND NEW.status='posted'
BEGIN
    SELECT RAISE(ABORT,'supplier_return_source_required')
    WHERE EXISTS (
        SELECT 1 FROM supplier_return_lines srl
        WHERE srl.supplier_return_id=NEW.id
          AND (srl.purchase_order_line_id IS NULL
               OR srl.purchase_receipt_line_id IS NULL
               OR srl.supplier_bill_line_id IS NOT NULL)
    );

    SELECT RAISE(ABORT,'supplier_return_source_mismatch')
    WHERE EXISTS (
        SELECT 1
        FROM supplier_return_lines srl
        JOIN purchase_receipt_lines prl
          ON prl.id=srl.purchase_receipt_line_id
        JOIN purchase_receipts pr
          ON pr.id=prl.receipt_id AND pr.status='posted'
        JOIN purchase_orders po ON po.id=pr.purchase_order_id
        JOIN purchase_order_lines pol ON pol.id=prl.purchase_order_line_id
        WHERE srl.supplier_return_id=NEW.id
          AND (po.supplier_id<>NEW.supplier_id
               OR pol.id<>srl.purchase_order_line_id
               OR pol.inventory_item_id<>srl.inventory_item_id
               OR prl.unit_cost_minor<>srl.unit_cost_minor)
    );

    SELECT RAISE(ABORT,'supplier_return_unbilled_quantity_exceeded')
    WHERE EXISTS (
        SELECT 1
        FROM supplier_return_lines srl
        JOIN purchase_receipt_lines prl
          ON prl.id=srl.purchase_receipt_line_id
        WHERE srl.supplier_return_id=NEW.id
          AND srl.returned_quantity > (
              prl.received_quantity
              - COALESCE((
                  SELECT SUM(sbl.invoiced_quantity)
                  FROM supplier_bill_lines sbl
                  JOIN supplier_bills sb ON sb.id=sbl.bill_id
                  WHERE sbl.purchase_receipt_line_id=prl.id
                    AND sb.status<>'cancelled'
                ),0)
              - COALESCE((
                  SELECT SUM(existing.returned_quantity)
                  FROM supplier_return_lines existing
                  JOIN supplier_returns existing_header
                    ON existing_header.id=existing.supplier_return_id
                  WHERE existing.purchase_receipt_line_id=prl.id
                    AND existing_header.status='posted'
                    AND existing_header.id<>NEW.id
                ),0)
              - COALESCE((
                  SELECT SUM(legacy.returned_quantity)
                  FROM supplier_return_lines legacy
                  JOIN supplier_returns legacy_header
                    ON legacy_header.id=legacy.supplier_return_id
                  WHERE legacy_header.supplier_id=NEW.supplier_id
                    AND legacy.inventory_item_id=srl.inventory_item_id
                    AND legacy.purchase_receipt_line_id IS NULL
                    AND legacy_header.status='posted'
                ),0)
          )
    );
END;

UPDATE app_info SET schema_version=21 WHERE id=1;
