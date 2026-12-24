-- Supplier returns are immutable source documents; posting removes stock atomically.
CREATE TABLE IF NOT EXISTS supplier_returns (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    return_number TEXT NOT NULL COLLATE NOCASE UNIQUE
        CHECK (length(trim(return_number)) BETWEEN 1 AND 40),
    supplier_id TEXT NOT NULL REFERENCES suppliers(id) ON DELETE RESTRICT,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'posted', 'cancelled')),
    notes TEXT CHECK (notes IS NULL OR length(notes) <= 2000),
    created_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    posted_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    created_at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1)
);
CREATE INDEX IF NOT EXISTS ix_supplier_returns_supplier ON supplier_returns(supplier_id, created_at_utc DESC);

CREATE TABLE IF NOT EXISTS supplier_return_lines (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    supplier_return_id TEXT NOT NULL REFERENCES supplier_returns(id) ON DELETE RESTRICT,
    inventory_item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    sku_snapshot TEXT NOT NULL CHECK (length(trim(sku_snapshot)) BETWEEN 1 AND 64),
    name_snapshot TEXT NOT NULL CHECK (length(trim(name_snapshot)) BETWEEN 1 AND 160),
    returned_quantity INTEGER NOT NULL CHECK (returned_quantity > 0),
    unit_cost_minor INTEGER NOT NULL CHECK (unit_cost_minor >= 0),
    UNIQUE (supplier_return_id, inventory_item_id)
);
CREATE INDEX IF NOT EXISTS ix_supplier_return_lines_return ON supplier_return_lines(supplier_return_id, id);

CREATE TRIGGER IF NOT EXISTS trg_supplier_return_lines_insert_draft
BEFORE INSERT ON supplier_return_lines
WHEN (SELECT status FROM supplier_returns WHERE id = NEW.supplier_return_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'supplier_return_not_draft'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_return_lines_update_draft
BEFORE UPDATE ON supplier_return_lines
WHEN (SELECT status FROM supplier_returns WHERE id = OLD.supplier_return_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'posted_supplier_return_is_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_return_lines_delete_draft
BEFORE DELETE ON supplier_return_lines
WHEN (SELECT status FROM supplier_returns WHERE id = OLD.supplier_return_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'posted_supplier_return_is_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_return_posted_immutable
BEFORE UPDATE ON supplier_returns
WHEN OLD.status = 'posted'
BEGIN SELECT RAISE(ABORT, 'posted_supplier_return_is_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_return_no_delete
BEFORE DELETE ON supplier_returns
BEGIN SELECT RAISE(ABORT, 'supplier_returns_are_retained'); END;

UPDATE app_info SET schema_version = 6 WHERE id = 1;
