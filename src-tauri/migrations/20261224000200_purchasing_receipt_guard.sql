-- Correct the order-line guard so receipt posting may advance received_quantity.
-- Snapshot and commercial terms remain immutable after the order is placed.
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
            OR OLD.ordered_quantity <> NEW.ordered_quantity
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

UPDATE app_info SET schema_version = 5 WHERE id = 1;
