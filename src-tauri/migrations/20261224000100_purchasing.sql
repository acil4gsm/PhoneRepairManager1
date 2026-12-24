-- Supplier and purchasing workflow. Additive only; existing shop records and keys are untouched.
-- Posted receipts are immutable source documents. Stock is changed only by posting a receipt.
-- All money is stored as integer DZD minor units.

CREATE TABLE IF NOT EXISTS suppliers (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    supplier_code TEXT NOT NULL COLLATE NOCASE UNIQUE
        CHECK (length(trim(supplier_code)) BETWEEN 1 AND 64),
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 160),
    phone TEXT CHECK (phone IS NULL OR length(phone) <= 40),
    email TEXT CHECK (email IS NULL OR length(email) <= 254),
    address TEXT CHECK (address IS NULL OR length(address) <= 500),
    notes TEXT CHECK (notes IS NULL OR length(notes) <= 2000),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1)
);
CREATE INDEX IF NOT EXISTS ix_suppliers_name ON suppliers(name COLLATE NOCASE, supplier_code);

CREATE TABLE IF NOT EXISTS purchase_orders (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    po_number TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (length(trim(po_number)) BETWEEN 1 AND 40),
    supplier_id TEXT NOT NULL REFERENCES suppliers(id) ON DELETE RESTRICT,
    status TEXT NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft', 'ordered', 'partially_received', 'received', 'cancelled')),
    ordered_at_utc TEXT,
    notes TEXT CHECK (notes IS NULL OR length(notes) <= 2000),
    created_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1)
);
CREATE INDEX IF NOT EXISTS ix_purchase_orders_supplier ON purchase_orders(supplier_id, created_at_utc DESC);
CREATE INDEX IF NOT EXISTS ix_purchase_orders_status ON purchase_orders(status, created_at_utc DESC);

CREATE TABLE IF NOT EXISTS purchase_order_lines (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    purchase_order_id TEXT NOT NULL REFERENCES purchase_orders(id) ON DELETE RESTRICT,
    inventory_item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    sku_snapshot TEXT NOT NULL CHECK (length(trim(sku_snapshot)) BETWEEN 1 AND 64),
    name_snapshot TEXT NOT NULL CHECK (length(trim(name_snapshot)) BETWEEN 1 AND 160),
    unit_cost_minor INTEGER NOT NULL CHECK (unit_cost_minor >= 0),
    ordered_quantity INTEGER NOT NULL CHECK (ordered_quantity > 0),
    received_quantity INTEGER NOT NULL DEFAULT 0
        CHECK (received_quantity >= 0 AND received_quantity <= ordered_quantity),
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    UNIQUE (purchase_order_id, inventory_item_id)
);
CREATE INDEX IF NOT EXISTS ix_purchase_order_lines_order ON purchase_order_lines(purchase_order_id, id);

CREATE TABLE IF NOT EXISTS purchase_receipts (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    receipt_number TEXT NOT NULL COLLATE NOCASE UNIQUE
        CHECK (length(trim(receipt_number)) BETWEEN 1 AND 40),
    purchase_order_id TEXT NOT NULL REFERENCES purchase_orders(id) ON DELETE RESTRICT,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'posted', 'cancelled')),
    received_at_utc TEXT,
    notes TEXT CHECK (notes IS NULL OR length(notes) <= 2000),
    created_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    posted_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1)
);
CREATE INDEX IF NOT EXISTS ix_purchase_receipts_order ON purchase_receipts(purchase_order_id, created_at_utc DESC);

CREATE TABLE IF NOT EXISTS purchase_receipt_lines (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    receipt_id TEXT NOT NULL REFERENCES purchase_receipts(id) ON DELETE RESTRICT,
    purchase_order_line_id TEXT NOT NULL REFERENCES purchase_order_lines(id) ON DELETE RESTRICT,
    received_quantity INTEGER NOT NULL CHECK (received_quantity > 0),
    unit_cost_minor INTEGER NOT NULL CHECK (unit_cost_minor >= 0),
    UNIQUE (receipt_id, purchase_order_line_id)
);
CREATE INDEX IF NOT EXISTS ix_purchase_receipt_lines_order_line ON purchase_receipt_lines(purchase_order_line_id);

-- A posted receipt line can create exactly one stock movement; compensating corrections
-- use separate, explicitly audited movements and never rewrite the original.
CREATE UNIQUE INDEX IF NOT EXISTS ux_inventory_movement_source
ON inventory_movements(reference_type, reference_id)
WHERE reference_type IS NOT NULL AND reference_id IS NOT NULL;

CREATE TRIGGER IF NOT EXISTS trg_purchase_order_lines_insert_draft
BEFORE INSERT ON purchase_order_lines
WHEN (SELECT status FROM purchase_orders WHERE id = NEW.purchase_order_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'purchase_order_not_draft'); END;

CREATE TRIGGER IF NOT EXISTS trg_purchase_order_lines_update_guard
BEFORE UPDATE ON purchase_order_lines
WHEN (SELECT status FROM purchase_orders WHERE id = OLD.purchase_order_id) <> 'draft'
  OR (SELECT status FROM purchase_orders WHERE id = NEW.purchase_order_id) <> 'draft'
  OR (OLD.received_quantity > 0 AND (
       OLD.inventory_item_id <> NEW.inventory_item_id
       OR OLD.sku_snapshot <> NEW.sku_snapshot
       OR OLD.name_snapshot <> NEW.name_snapshot
       OR OLD.unit_cost_minor <> NEW.unit_cost_minor
  ))
BEGIN SELECT RAISE(ABORT, 'received_purchase_order_line_is_locked'); END;

CREATE TRIGGER IF NOT EXISTS trg_purchase_order_lines_no_delete_after_receipt
BEFORE DELETE ON purchase_order_lines
WHEN OLD.received_quantity > 0
  OR (SELECT status FROM purchase_orders WHERE id = OLD.purchase_order_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'purchase_order_line_is_locked'); END;

CREATE TRIGGER IF NOT EXISTS trg_purchase_receipt_lines_insert_draft
BEFORE INSERT ON purchase_receipt_lines
WHEN (SELECT status FROM purchase_receipts WHERE id = NEW.receipt_id) <> 'draft'
  OR (SELECT status FROM purchase_orders po JOIN purchase_receipts pr ON pr.purchase_order_id = po.id WHERE pr.id = NEW.receipt_id) NOT IN ('ordered', 'partially_received')
  OR NOT EXISTS (
      SELECT 1 FROM purchase_order_lines pol
      JOIN purchase_receipts pr ON pr.purchase_order_id = pol.purchase_order_id
      WHERE pr.id = NEW.receipt_id
        AND pol.id = NEW.purchase_order_line_id
        AND pol.received_quantity + NEW.received_quantity <= pol.ordered_quantity
  )
BEGIN SELECT RAISE(ABORT, 'invalid_purchase_receipt_line'); END;

CREATE TRIGGER IF NOT EXISTS trg_purchase_receipt_lines_update_draft
BEFORE UPDATE ON purchase_receipt_lines
WHEN (SELECT status FROM purchase_receipts WHERE id = OLD.receipt_id) <> 'draft'
  OR (SELECT status FROM purchase_receipts WHERE id = NEW.receipt_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'posted_purchase_receipt_is_immutable'); END;

CREATE TRIGGER IF NOT EXISTS trg_purchase_receipt_lines_delete_draft
BEFORE DELETE ON purchase_receipt_lines
WHEN (SELECT status FROM purchase_receipts WHERE id = OLD.receipt_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'posted_purchase_receipt_is_immutable'); END;

CREATE TRIGGER IF NOT EXISTS trg_purchase_receipt_posted_immutable
BEFORE UPDATE ON purchase_receipts
WHEN OLD.status = 'posted'
BEGIN SELECT RAISE(ABORT, 'posted_purchase_receipt_is_immutable'); END;

CREATE TRIGGER IF NOT EXISTS trg_purchase_receipt_no_delete
BEFORE DELETE ON purchase_receipts
BEGIN SELECT RAISE(ABORT, 'purchase_receipts_are_retained'); END;

CREATE TRIGGER IF NOT EXISTS trg_purchase_order_no_delete
BEFORE DELETE ON purchase_orders
BEGIN SELECT RAISE(ABORT, 'purchase_orders_are_retained'); END;

UPDATE app_info SET schema_version = 4 WHERE id = 1;
