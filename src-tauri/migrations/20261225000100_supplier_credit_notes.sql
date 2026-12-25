-- Additive supplier invoice provenance and supplier credit-note foundation.
-- Legacy aggregate bill/return lines remain NULL/unmatched; no historical links are fabricated.
PRAGMA foreign_keys = ON;

ALTER TABLE supplier_bill_lines
    ADD COLUMN purchase_order_line_id TEXT REFERENCES purchase_order_lines(id) ON DELETE RESTRICT;
ALTER TABLE supplier_bill_lines
    ADD COLUMN purchase_receipt_line_id TEXT REFERENCES purchase_receipt_lines(id) ON DELETE RESTRICT;
ALTER TABLE supplier_bill_lines
    ADD COLUMN inventory_item_id TEXT REFERENCES inventory_items(id) ON DELETE RESTRICT;
ALTER TABLE supplier_bill_lines
    ADD COLUMN invoiced_quantity INTEGER CHECK(invoiced_quantity IS NULL OR invoiced_quantity > 0);
ALTER TABLE supplier_bill_lines
    ADD COLUMN unit_cost_minor INTEGER CHECK(unit_cost_minor IS NULL OR unit_cost_minor >= 0);
ALTER TABLE supplier_bill_lines
    ADD COLUMN base_amount_minor INTEGER CHECK(base_amount_minor IS NULL OR base_amount_minor > 0);

CREATE INDEX IF NOT EXISTS ix_supplier_bill_lines_receipt
    ON supplier_bill_lines(purchase_receipt_line_id)
    WHERE purchase_receipt_line_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_supplier_bill_lines_po_line
    ON supplier_bill_lines(purchase_order_line_id)
    WHERE purchase_order_line_id IS NOT NULL;

ALTER TABLE supplier_return_lines
    ADD COLUMN purchase_order_line_id TEXT REFERENCES purchase_order_lines(id) ON DELETE RESTRICT;
ALTER TABLE supplier_return_lines
    ADD COLUMN purchase_receipt_line_id TEXT REFERENCES purchase_receipt_lines(id) ON DELETE RESTRICT;
ALTER TABLE supplier_return_lines
    ADD COLUMN supplier_bill_line_id TEXT REFERENCES supplier_bill_lines(id) ON DELETE RESTRICT;

CREATE INDEX IF NOT EXISTS ix_supplier_return_lines_receipt
    ON supplier_return_lines(purchase_receipt_line_id)
    WHERE purchase_receipt_line_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_supplier_return_lines_bill_line
    ON supplier_return_lines(supplier_bill_line_id)
    WHERE supplier_bill_line_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS supplier_credit_notes (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
    credit_note_number TEXT NOT NULL UNIQUE COLLATE NOCASE
        CHECK(length(trim(credit_note_number)) BETWEEN 1 AND 48),
    supplier_bill_id TEXT NOT NULL REFERENCES supplier_bills(id) ON DELETE RESTRICT,
    supplier_id TEXT NOT NULL REFERENCES suppliers(id) ON DELETE RESTRICT,
    currency_code TEXT NOT NULL CHECK(currency_code IN ('DZD','EUR','USD')),
    fx_rate_micros INTEGER NOT NULL CHECK(fx_rate_micros > 0),
    total_minor INTEGER NOT NULL CHECK(total_minor > 0),
    base_total_minor INTEGER NOT NULL CHECK(base_total_minor > 0),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 1 AND 500),
    status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','posted','cancelled')),
    created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    posted_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    posted_at_utc TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK(version >= 1),
    CHECK((status='posted' AND posted_at_utc IS NOT NULL AND posted_by_user_id IS NOT NULL)
       OR (status<>'posted' AND posted_at_utc IS NULL AND posted_by_user_id IS NULL))
);
CREATE INDEX IF NOT EXISTS ix_supplier_credit_notes_bill
    ON supplier_credit_notes(supplier_bill_id,status,created_at_utc DESC);
CREATE INDEX IF NOT EXISTS ix_supplier_credit_notes_supplier
    ON supplier_credit_notes(supplier_id,status,created_at_utc DESC);

CREATE TABLE IF NOT EXISTS supplier_credit_note_lines (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
    supplier_credit_note_id TEXT NOT NULL REFERENCES supplier_credit_notes(id) ON DELETE RESTRICT,
    supplier_bill_line_id TEXT NOT NULL REFERENCES supplier_bill_lines(id) ON DELETE RESTRICT,
    purchase_receipt_line_id TEXT REFERENCES purchase_receipt_lines(id) ON DELETE RESTRICT,
    inventory_item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    sku_snapshot TEXT NOT NULL CHECK(length(trim(sku_snapshot)) BETWEEN 1 AND 64),
    name_snapshot TEXT NOT NULL CHECK(length(trim(name_snapshot)) BETWEEN 1 AND 160),
    credited_quantity INTEGER NOT NULL CHECK(credited_quantity > 0),
    unit_cost_minor INTEGER NOT NULL CHECK(unit_cost_minor >= 0),
    amount_minor INTEGER NOT NULL CHECK(amount_minor > 0),
    base_amount_minor INTEGER NOT NULL CHECK(base_amount_minor > 0),
    UNIQUE(supplier_credit_note_id,supplier_bill_line_id)
);
CREATE INDEX IF NOT EXISTS ix_supplier_credit_note_lines_bill_line
    ON supplier_credit_note_lines(supplier_bill_line_id);

-- A source bill line must belong to the same supplier as its credit note.
CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_line_source_match
BEFORE INSERT ON supplier_credit_note_lines
BEGIN
    SELECT RAISE(ABORT,'supplier_credit_note_bill_mismatch')
    WHERE (SELECT sb.supplier_id FROM supplier_credit_notes scn
           JOIN supplier_bills sb ON sb.id=scn.supplier_bill_id
           WHERE scn.id=NEW.supplier_credit_note_id)
       IS NOT (SELECT sb.supplier_id FROM supplier_bill_lines sbl
               JOIN supplier_bills sb ON sb.id=sbl.bill_id
               WHERE sbl.id=NEW.supplier_bill_line_id);

    SELECT RAISE(ABORT,'supplier_credit_note_line_item_mismatch')
    WHERE NEW.inventory_item_id IS NOT
          (SELECT inventory_item_id FROM supplier_bill_lines WHERE id=NEW.supplier_bill_line_id);
END;

CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_line_insert_draft
BEFORE INSERT ON supplier_credit_note_lines
WHEN (SELECT status FROM supplier_credit_notes WHERE id=NEW.supplier_credit_note_id)<>'draft'
BEGIN SELECT RAISE(ABORT,'supplier_credit_note_not_draft'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_line_quantity_limit
BEFORE INSERT ON supplier_credit_note_lines
BEGIN
    SELECT RAISE(ABORT,'supplier_credit_note_quantity_exceeded')
    WHERE NEW.credited_quantity >
      (SELECT COALESCE(sbl.invoiced_quantity,0)
              - COALESCE((SELECT SUM(existing.credited_quantity)
                          FROM supplier_credit_note_lines existing
                          JOIN supplier_credit_notes existing_note
                            ON existing_note.id=existing.supplier_credit_note_id
                          WHERE existing.supplier_bill_line_id=NEW.supplier_bill_line_id
                            AND existing_note.status='posted'),0)
       FROM supplier_bill_lines sbl WHERE sbl.id=NEW.supplier_bill_line_id);
END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_line_update_immutable
BEFORE UPDATE ON supplier_credit_note_lines
BEGIN SELECT RAISE(ABORT,'supplier_credit_note_lines_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_line_delete_immutable
BEFORE DELETE ON supplier_credit_note_lines
BEGIN SELECT RAISE(ABORT,'supplier_credit_note_lines_are_retained'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_post_immutable
BEFORE UPDATE ON supplier_credit_notes
WHEN OLD.status='posted'
BEGIN SELECT RAISE(ABORT,'posted_supplier_credit_note_is_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_no_delete
BEFORE DELETE ON supplier_credit_notes
BEGIN SELECT RAISE(ABORT,'supplier_credit_notes_are_retained'); END;

UPDATE app_info SET schema_version=14 WHERE id=1;
