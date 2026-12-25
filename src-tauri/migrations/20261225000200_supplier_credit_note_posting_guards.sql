-- Posting-time validation for supplier credit notes.
-- Drafts may be prepared independently; limits are rechecked atomically at posting.
PRAGMA foreign_keys = ON;

CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_post_validate
BEFORE UPDATE OF status ON supplier_credit_notes
WHEN OLD.status='draft' AND NEW.status='posted'
BEGIN
    SELECT RAISE(ABORT,'supplier_credit_note_bill_mismatch')
    WHERE NEW.supplier_id IS NOT (SELECT supplier_id FROM supplier_bills WHERE id=NEW.supplier_bill_id);

    SELECT RAISE(ABORT,'supplier_credit_note_currency_mismatch')
    WHERE NEW.currency_code IS NOT (SELECT currency_code FROM supplier_bills WHERE id=NEW.supplier_bill_id)
       OR NEW.fx_rate_micros IS NOT (SELECT fx_rate_micros FROM supplier_bills WHERE id=NEW.supplier_bill_id);

    SELECT RAISE(ABORT,'supplier_credit_note_bill_not_postable')
    WHERE (SELECT status FROM supplier_bills WHERE id=NEW.supplier_bill_id) NOT IN ('issued','partially_paid','paid');

    SELECT RAISE(ABORT,'supplier_credit_note_empty')
    WHERE NOT EXISTS (SELECT 1 FROM supplier_credit_note_lines WHERE supplier_credit_note_id=NEW.id);

    SELECT RAISE(ABORT,'supplier_credit_note_total_mismatch')
    WHERE NEW.total_minor <> (SELECT COALESCE(SUM(amount_minor),0) FROM supplier_credit_note_lines WHERE supplier_credit_note_id=NEW.id)
       OR NEW.base_total_minor <> (SELECT COALESCE(SUM(base_amount_minor),0) FROM supplier_credit_note_lines WHERE supplier_credit_note_id=NEW.id);

    SELECT RAISE(ABORT,'supplier_credit_note_amount_exceeded')
    WHERE EXISTS (
        SELECT 1
        FROM supplier_credit_note_lines current_line
        JOIN supplier_bill_lines source_line ON source_line.id=current_line.supplier_bill_line_id
        WHERE current_line.supplier_credit_note_id=NEW.id
          AND (
            current_line.credited_quantity >
              COALESCE(source_line.invoiced_quantity,0) -
              COALESCE((SELECT SUM(prior_line.credited_quantity)
                        FROM supplier_credit_note_lines prior_line
                        JOIN supplier_credit_notes prior_note
                          ON prior_note.id=prior_line.supplier_credit_note_id
                        WHERE prior_line.supplier_bill_line_id=current_line.supplier_bill_line_id
                          AND prior_note.status='posted'),0)
            OR current_line.amount_minor >
              COALESCE(source_line.amount_minor,0) -
              COALESCE((SELECT SUM(prior_line.amount_minor)
                        FROM supplier_credit_note_lines prior_line
                        JOIN supplier_credit_notes prior_note
                          ON prior_note.id=prior_line.supplier_credit_note_id
                        WHERE prior_line.supplier_bill_line_id=current_line.supplier_bill_line_id
                          AND prior_note.status='posted'),0)
            OR current_line.base_amount_minor >
              COALESCE(source_line.base_amount_minor,0) -
              COALESCE((SELECT SUM(prior_line.base_amount_minor)
                        FROM supplier_credit_note_lines prior_line
                        JOIN supplier_credit_notes prior_note
                          ON prior_note.id=prior_line.supplier_credit_note_id
                        WHERE prior_line.supplier_bill_line_id=current_line.supplier_bill_line_id
                          AND prior_note.status='posted'),0)
          )
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_note_receipt_source_match
BEFORE INSERT ON supplier_credit_note_lines
BEGIN
    SELECT RAISE(ABORT,'supplier_credit_note_receipt_mismatch')
    WHERE NEW.purchase_receipt_line_id IS NOT
          (SELECT purchase_receipt_line_id FROM supplier_bill_lines WHERE id=NEW.supplier_bill_line_id);
END;

UPDATE app_info SET schema_version=15 WHERE id=1;
