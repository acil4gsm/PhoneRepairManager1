-- Allow ordered quantity changes on active orders while preserving received quantities and item snapshots.
DROP TRIGGER IF EXISTS trg_purchase_order_lines_update_guard;
CREATE TRIGGER trg_purchase_order_lines_update_guard
BEFORE UPDATE ON purchase_order_lines
WHEN
    (SELECT status FROM purchase_orders WHERE id = OLD.purchase_order_id) NOT IN ('draft', 'ordered', 'partially_received')
    OR (SELECT status FROM purchase_orders WHERE id = NEW.purchase_order_id) NOT IN ('draft', 'ordered', 'partially_received')
    OR (
        (SELECT status FROM purchase_orders WHERE id = OLD.purchase_order_id) IN ('ordered', 'partially_received')
        AND (
            OLD.purchase_order_id <> NEW.purchase_order_id
            OR OLD.inventory_item_id <> NEW.inventory_item_id
            OR OLD.sku_snapshot <> NEW.sku_snapshot
            OR OLD.name_snapshot <> NEW.name_snapshot
            OR OLD.unit_cost_minor <> NEW.unit_cost_minor
        )
    )
    OR (
        OLD.received_quantity > 0
        AND (
            OLD.inventory_item_id <> NEW.inventory_item_id
            OR OLD.sku_snapshot <> NEW.sku_snapshot
            OR OLD.name_snapshot <> NEW.name_snapshot
            OR OLD.unit_cost_minor <> NEW.unit_cost_minor
        )
    )
BEGIN
    SELECT RAISE(ABORT, 'purchase_order_line_terms_are_locked');
END;

UPDATE app_info SET schema_version = 7 WHERE id = 1;
