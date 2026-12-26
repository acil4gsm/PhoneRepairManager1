-- Phase 6: auditable bank statement reconciliation. A bank transaction can be cleared once only.
-- Bank transactions are the immutable book-side source records for statement matching.
CREATE TABLE IF NOT EXISTS bank_transactions (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  transaction_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  direction TEXT NOT NULL CHECK(direction IN ('in','out')),
  amount_minor INTEGER NOT NULL CHECK(amount_minor>0),
  description TEXT NOT NULL,
  reference_text TEXT,
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_bank_transactions_created ON bank_transactions(created_at_utc DESC);
CREATE TRIGGER IF NOT EXISTS trg_bank_transactions_immutable_update
BEFORE UPDATE ON bank_transactions
BEGIN SELECT RAISE(ABORT,'bank_transactions_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_bank_transactions_immutable_delete
BEFORE DELETE ON bank_transactions
BEGIN SELECT RAISE(ABORT,'bank_transactions_are_retained'); END;

CREATE TABLE IF NOT EXISTS bank_reconciliations (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  reconciliation_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  period_start_utc TEXT NOT NULL,
  period_end_utc TEXT NOT NULL,
  statement_opening_minor INTEGER NOT NULL CHECK(statement_opening_minor>=0),
  statement_closing_minor INTEGER NOT NULL CHECK(statement_closing_minor>=0),
  statement_movement_minor INTEGER NOT NULL,
  book_movement_minor INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','posted')),
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  CHECK(period_start_utc<period_end_utc),
  CHECK(statement_movement_minor=statement_closing_minor-statement_opening_minor),
  CHECK(book_movement_minor=statement_movement_minor)
);

CREATE TABLE IF NOT EXISTS bank_reconciliation_items (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  reconciliation_id TEXT NOT NULL REFERENCES bank_reconciliations(id) ON DELETE RESTRICT,
  bank_transaction_id TEXT NOT NULL UNIQUE REFERENCES bank_transactions(id) ON DELETE RESTRICT,
  transaction_number_snapshot TEXT NOT NULL,
  direction TEXT NOT NULL CHECK(direction IN ('in','out')),
  amount_minor INTEGER NOT NULL CHECK(amount_minor>0),
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE(reconciliation_id,bank_transaction_id)
);

CREATE INDEX IF NOT EXISTS idx_bank_reconciliations_date ON bank_reconciliations(period_end_utc DESC);
CREATE INDEX IF NOT EXISTS idx_bank_reconciliation_items_header ON bank_reconciliation_items(reconciliation_id);

CREATE TRIGGER IF NOT EXISTS trg_bank_reconciliation_item_draft
BEFORE INSERT ON bank_reconciliation_items
BEGIN
  SELECT RAISE(ABORT,'bank_reconciliation_is_not_draft')
  WHERE (SELECT status FROM bank_reconciliations WHERE id=NEW.reconciliation_id)<>'draft';
END;

CREATE TRIGGER IF NOT EXISTS trg_bank_reconciliation_item_period
BEFORE INSERT ON bank_reconciliation_items
BEGIN
  SELECT RAISE(ABORT,'bank_transaction_outside_reconciliation_period')
  WHERE (SELECT created_at_utc FROM bank_transactions WHERE id=NEW.bank_transaction_id)
    < (SELECT period_start_utc FROM bank_reconciliations WHERE id=NEW.reconciliation_id)
     OR (SELECT created_at_utc FROM bank_transactions WHERE id=NEW.bank_transaction_id)
    >= (SELECT period_end_utc FROM bank_reconciliations WHERE id=NEW.reconciliation_id);
END;

CREATE TRIGGER IF NOT EXISTS trg_bank_reconciliation_item_snapshot_matches
BEFORE INSERT ON bank_reconciliation_items
BEGIN
  SELECT RAISE(ABORT,'bank_reconciliation_item_snapshot_mismatch')
  WHERE (SELECT transaction_number FROM bank_transactions WHERE id=NEW.bank_transaction_id) IS NOT NEW.transaction_number_snapshot
     OR (SELECT direction FROM bank_transactions WHERE id=NEW.bank_transaction_id) IS NOT NEW.direction
     OR (SELECT amount_minor FROM bank_transactions WHERE id=NEW.bank_transaction_id) <> NEW.amount_minor;
END;

CREATE TRIGGER IF NOT EXISTS trg_bank_reconciliation_post_balance
BEFORE UPDATE OF status ON bank_reconciliations
WHEN OLD.status='draft' AND NEW.status='posted'
BEGIN
  SELECT RAISE(ABORT,'bank_reconciliation_movement_mismatch')
  WHERE
    COALESCE((SELECT SUM(amount_minor) FROM bank_reconciliation_items WHERE reconciliation_id=OLD.id AND direction='in'),0)
    - COALESCE((SELECT SUM(amount_minor) FROM bank_reconciliation_items WHERE reconciliation_id=OLD.id AND direction='out'),0)
    <> OLD.book_movement_minor;
END;

CREATE TRIGGER IF NOT EXISTS trg_bank_reconciliation_immutable_update
BEFORE UPDATE ON bank_reconciliations WHEN OLD.status='posted'
BEGIN SELECT RAISE(ABORT,'bank_reconciliations_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_bank_reconciliation_immutable_delete
BEFORE DELETE ON bank_reconciliations
BEGIN SELECT RAISE(ABORT,'bank_reconciliations_are_retained'); END;
CREATE TRIGGER IF NOT EXISTS trg_bank_reconciliation_item_immutable_update
BEFORE UPDATE ON bank_reconciliation_items
BEGIN SELECT RAISE(ABORT,'bank_reconciliation_items_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_bank_reconciliation_item_immutable_delete
BEFORE DELETE ON bank_reconciliation_items
BEGIN SELECT RAISE(ABORT,'bank_reconciliation_items_are_immutable'); END;

UPDATE app_info SET schema_version=13 WHERE id=1;
