-- Bind every credit-note detail to the exact source bill, not merely its supplier.
-- A supplier may have multiple bills; same-supplier cross-bill allocation is invalid.
PRAGMA foreign_keys = ON;

CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_line_exact_source
BEFORE INSERT ON supplier_credit_note_lines
BEGIN
    SELECT RAISE(ABORT,'supplier_credit_note_bill_line_mismatch')
    WHERE (SELECT supplier_bill_id
           FROM supplier_credit_notes
           WHERE id=NEW.supplier_credit_note_id)
       IS NOT (SELECT bill_id
               FROM supplier_bill_lines
               WHERE id=NEW.supplier_bill_line_id);

    SELECT RAISE(ABORT,'supplier_credit_note_receipt_mismatch')
    WHERE NEW.purchase_receipt_line_id
       IS NOT (SELECT purchase_receipt_line_id
               FROM supplier_bill_lines
               WHERE id=NEW.supplier_bill_line_id);

    SELECT RAISE(ABORT,'supplier_credit_note_item_mismatch')
    WHERE NEW.inventory_item_id
       IS NOT (SELECT inventory_item_id
               FROM supplier_bill_lines
               WHERE id=NEW.supplier_bill_line_id);
END;

-- Recheck ownership at posting too, protecting against malformed rows inserted
-- before this trigger existed or imported into a test/legacy database.
CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_post_exact_source
BEFORE UPDATE OF status ON supplier_credit_notes
WHEN OLD.status='draft' AND NEW.status='posted'
BEGIN
    SELECT RAISE(ABORT,'supplier_credit_note_bill_line_mismatch')
    WHERE EXISTS (
        SELECT 1
        FROM supplier_credit_note_lines cnl
        JOIN supplier_bill_lines sbl ON sbl.id=cnl.supplier_bill_line_id
        WHERE cnl.supplier_credit_note_id=NEW.id
          AND sbl.bill_id IS NOT NEW.supplier_bill_id
    );

    SELECT RAISE(ABORT,'supplier_credit_note_source_snapshot_mismatch')
    WHERE EXISTS (
        SELECT 1
        FROM supplier_credit_note_lines cnl
        JOIN supplier_bill_lines sbl ON sbl.id=cnl.supplier_bill_line_id
        WHERE cnl.supplier_credit_note_id=NEW.id
          AND (
            cnl.inventory_item_id IS NOT sbl.inventory_item_id
            OR cnl.purchase_receipt_line_id IS NOT sbl.purchase_receipt_line_id
          )
    );
END;

UPDATE app_info SET schema_version=16 WHERE id=1;
