-- Enforce supplier-credit allocation limits at the database boundary as well as in commands.
-- This protects balances if another writer or future code path inserts allocations.
PRAGMA foreign_keys = ON;

CREATE TRIGGER IF NOT EXISTS trg_supplier_credit_allocation_balance_guard
BEFORE INSERT ON supplier_credit_allocations
BEGIN
    SELECT RAISE(ABORT,'supplier_credit_allocation_same_source_bill')
    WHERE NEW.supplier_bill_id = (
        SELECT supplier_bill_id FROM supplier_credit_notes
        WHERE id=NEW.supplier_credit_note_id
    );

    SELECT RAISE(ABORT,'supplier_credit_allocation_source_exceeded')
    WHERE NEW.amount_base_minor > (
        COALESCE((
            SELECT SUM(jl.debit_minor-jl.credit_minor)
            FROM journal_entries je
            JOIN journal_lines jl ON jl.journal_entry_id=je.id
            JOIN financial_accounts fa ON fa.id=jl.account_id
            WHERE je.source_type='supplier_credit_note'
              AND je.source_id=NEW.supplier_credit_note_id
              AND je.status='posted'
              AND fa.code='1300'
        ),0)
        - COALESCE((
            SELECT SUM(amount_base_minor)
            FROM supplier_credit_allocations
            WHERE supplier_credit_note_id=NEW.supplier_credit_note_id
        ),0)
    );

    SELECT RAISE(ABORT,'supplier_credit_allocation_bill_exceeded')
    WHERE NEW.amount_base_minor > (
        COALESCE((
            SELECT base_total_minor FROM supplier_bills
            WHERE id=NEW.supplier_bill_id
        ),0)
        - COALESCE((
            SELECT SUM(amount_base_minor) FROM supplier_payment_allocations
            WHERE supplier_bill_id=NEW.supplier_bill_id
        ),0)
        - COALESCE((
            SELECT SUM(base_total_minor) FROM supplier_credit_notes
            WHERE supplier_bill_id=NEW.supplier_bill_id AND status='posted'
        ),0)
        - COALESCE((
            SELECT SUM(amount_base_minor) FROM supplier_credit_allocations
            WHERE supplier_bill_id=NEW.supplier_bill_id
        ),0)
    );
END;

UPDATE app_info SET schema_version=22 WHERE id=1;
