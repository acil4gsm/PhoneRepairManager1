-- Phase 6 sales, POS settlement, cash, expenses and central double-entry ledger.
-- Additive only. Monetary amounts are integer minor units; base currency is DZD.
-- Foreign-currency documents retain the exact historical DZD conversion rate.
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS financial_accounts (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  code TEXT NOT NULL UNIQUE COLLATE BINARY,
  name_key TEXT NOT NULL,
  account_type TEXT NOT NULL CHECK(account_type IN ('asset','liability','equity','revenue','expense')),
  normal_side TEXT NOT NULL CHECK(normal_side IN ('debit','credit')),
  is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1))
);
INSERT OR IGNORE INTO financial_accounts(id,code,name_key,account_type,normal_side) VALUES
('20000000-0000-4000-8000-000000000001','1000','finance.account.cash','asset','debit'),
('20000000-0000-4000-8000-000000000002','1010','finance.account.bank','asset','debit'),
('20000000-0000-4000-8000-000000000003','1100','finance.account.receivables','asset','debit'),
('20000000-0000-4000-8000-000000000004','1200','finance.account.inventory','asset','debit'),
('20000000-0000-4000-8000-000000000005','2000','finance.account.payables','liability','credit'),
('20000000-0000-4000-8000-000000000006','2100','finance.account.customer_advances','liability','credit'),
('20000000-0000-4000-8000-000000000007','2200','finance.account.goods_received_not_invoiced','liability','credit'),
('20000000-0000-4000-8000-000000000008','4000','finance.account.sales_revenue','revenue','credit'),
('20000000-0000-4000-8000-000000000009','4100','finance.account.sales_returns','revenue','debit'),
('20000000-0000-4000-8000-000000000010','5000','finance.account.cost_of_goods_sold','expense','debit'),
('20000000-0000-4000-8000-000000000011','6000','finance.account.operating_expenses','expense','debit'),
('20000000-0000-4000-8000-000000000012','6100','finance.account.payment_fees','expense','debit');

CREATE TABLE IF NOT EXISTS journal_entries (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  entry_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  source_type TEXT NOT NULL CHECK(length(source_type) BETWEEN 2 AND 48),
  source_id TEXT NOT NULL CHECK(length(source_id)=36),
  description TEXT NOT NULL CHECK(length(trim(description)) BETWEEN 1 AND 240),
  status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','posted')),
  posted_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
  posted_at_utc TEXT,
  reverses_entry_id TEXT REFERENCES journal_entries(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE(source_type,source_id),
  CHECK((status='draft' AND posted_at_utc IS NULL) OR (status='posted' AND posted_at_utc IS NOT NULL))
);
CREATE INDEX IF NOT EXISTS ix_journal_entries_posted_time ON journal_entries(status,posted_at_utc DESC);
CREATE TABLE IF NOT EXISTS journal_lines (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  journal_entry_id TEXT NOT NULL REFERENCES journal_entries(id) ON DELETE RESTRICT,
  account_id TEXT NOT NULL REFERENCES financial_accounts(id) ON DELETE RESTRICT,
  debit_minor INTEGER NOT NULL DEFAULT 0 CHECK(debit_minor>=0),
  credit_minor INTEGER NOT NULL DEFAULT 0 CHECK(credit_minor>=0),
  memo TEXT CHECK(memo IS NULL OR length(memo)<=240),
  CHECK((debit_minor>0 AND credit_minor=0) OR (credit_minor>0 AND debit_minor=0))
);
CREATE INDEX IF NOT EXISTS ix_journal_lines_entry ON journal_lines(journal_entry_id);
CREATE INDEX IF NOT EXISTS ix_journal_lines_account ON journal_lines(account_id,journal_entry_id);
CREATE TRIGGER IF NOT EXISTS trg_journal_post_requires_two_lines
BEFORE UPDATE OF status ON journal_entries
WHEN OLD.status='draft' AND NEW.status='posted'
BEGIN
  SELECT CASE WHEN (SELECT COUNT(*) FROM journal_lines WHERE journal_entry_id=OLD.id)<2
    THEN RAISE(ABORT,'journal_requires_two_lines') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_journal_post_requires_balance
BEFORE UPDATE OF status ON journal_entries
WHEN OLD.status='draft' AND NEW.status='posted'
BEGIN
  SELECT CASE WHEN (SELECT COALESCE(SUM(debit_minor),0) FROM journal_lines WHERE journal_entry_id=OLD.id)
                       <> (SELECT COALESCE(SUM(credit_minor),0) FROM journal_lines WHERE journal_entry_id=OLD.id)
    THEN RAISE(ABORT,'journal_entry_not_balanced') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_journal_posted_immutable
BEFORE UPDATE ON journal_entries WHEN OLD.status='posted'
BEGIN SELECT RAISE(ABORT,'posted_journal_is_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_journal_no_delete_posted
BEFORE DELETE ON journal_entries WHEN OLD.status='posted'
BEGIN SELECT RAISE(ABORT,'posted_journal_is_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_journal_lines_lock_update
BEFORE UPDATE ON journal_lines
WHEN (SELECT status FROM journal_entries WHERE id=OLD.journal_entry_id)='posted'
BEGIN SELECT RAISE(ABORT,'posted_journal_lines_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_journal_lines_lock_delete
BEFORE DELETE ON journal_lines
WHEN (SELECT status FROM journal_entries WHERE id=OLD.journal_entry_id)='posted'
BEGIN SELECT RAISE(ABORT,'posted_journal_lines_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_journal_lines_lock_insert
BEFORE INSERT ON journal_lines
WHEN (SELECT status FROM journal_entries WHERE id=NEW.journal_entry_id)<>'draft'
BEGIN SELECT RAISE(ABORT,'posted_journal_lines_are_immutable'); END;

CREATE TABLE IF NOT EXISTS fx_rates (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  currency_code TEXT NOT NULL CHECK(currency_code IN ('EUR','USD')),
  effective_at_utc TEXT NOT NULL,
  rate_micros INTEGER NOT NULL CHECK(rate_micros>0),
  source_note TEXT CHECK(source_note IS NULL OR length(source_note)<=240),
  created_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE(currency_code,effective_at_utc)
);
CREATE INDEX IF NOT EXISTS ix_fx_rates_effective ON fx_rates(currency_code,effective_at_utc DESC);
CREATE TRIGGER IF NOT EXISTS trg_fx_rates_immutable_update BEFORE UPDATE ON fx_rates
BEGIN SELECT RAISE(ABORT,'fx_rates_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_fx_rates_immutable_delete BEFORE DELETE ON fx_rates
BEGIN SELECT RAISE(ABORT,'fx_rates_are_immutable'); END;

CREATE TABLE IF NOT EXISTS cash_register_sessions (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  register_code TEXT NOT NULL DEFAULT 'main' COLLATE NOCASE,
  opened_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  opened_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  opening_cash_minor INTEGER NOT NULL CHECK(opening_cash_minor>=0),
  closed_by_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
  closed_at_utc TEXT,
  expected_cash_minor INTEGER,
  actual_cash_minor INTEGER,
  difference_minor INTEGER,
  status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','closed')),
  version INTEGER NOT NULL DEFAULT 1 CHECK(version>=1),
  CHECK((status='open' AND closed_at_utc IS NULL AND actual_cash_minor IS NULL)
     OR (status='closed' AND closed_at_utc IS NOT NULL AND actual_cash_minor>=0))
);
CREATE UNIQUE INDEX IF NOT EXISTS ux_cash_register_one_open ON cash_register_sessions(register_code) WHERE status='open';
CREATE INDEX IF NOT EXISTS ix_cash_sessions_time ON cash_register_sessions(opened_at_utc DESC);
CREATE TABLE IF NOT EXISTS cash_register_transactions (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  session_id TEXT NOT NULL REFERENCES cash_register_sessions(id) ON DELETE RESTRICT,
  transaction_type TEXT NOT NULL CHECK(transaction_type IN ('opening','cash_in','cash_out','adjustment')),
  amount_minor INTEGER NOT NULL CHECK(amount_minor>0),
  source_type TEXT NOT NULL CHECK(length(source_type) BETWEEN 2 AND 48),
  source_id TEXT NOT NULL CHECK(length(source_id)=36),
  note TEXT CHECK(note IS NULL OR length(note)<=500),
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE(source_type,source_id)
);
CREATE INDEX IF NOT EXISTS ix_cash_tx_session ON cash_register_transactions(session_id,created_at_utc);

CREATE TABLE IF NOT EXISTS sales (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  operation_uuid TEXT NOT NULL UNIQUE CHECK(length(operation_uuid) BETWEEN 16 AND 80),
  customer_id TEXT REFERENCES customers(id) ON DELETE RESTRICT,
  sale_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  status TEXT NOT NULL DEFAULT 'posted' CHECK(status IN ('posted','reversed')),
  currency_code TEXT NOT NULL DEFAULT 'DZD' CHECK(currency_code IN ('DZD','EUR','USD')),
  fx_rate_micros INTEGER NOT NULL DEFAULT 1000000 CHECK(fx_rate_micros>0),
  subtotal_minor INTEGER NOT NULL CHECK(subtotal_minor>=0),
  discount_minor INTEGER NOT NULL DEFAULT 0 CHECK(discount_minor>=0),
  total_minor INTEGER NOT NULL CHECK(total_minor>=0),
  base_total_minor INTEGER NOT NULL CHECK(base_total_minor>=0),
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS ix_sales_customer_time ON sales(customer_id,created_at_utc DESC);
CREATE TABLE IF NOT EXISTS invoices (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  invoice_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  sale_id TEXT NOT NULL UNIQUE REFERENCES sales(id) ON DELETE RESTRICT,
  customer_id TEXT REFERENCES customers(id) ON DELETE RESTRICT,
  status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','issued','credited')),
  currency_code TEXT NOT NULL CHECK(currency_code IN ('DZD','EUR','USD')),
  fx_rate_micros INTEGER NOT NULL CHECK(fx_rate_micros>0),
  subtotal_minor INTEGER NOT NULL CHECK(subtotal_minor>=0),
  discount_minor INTEGER NOT NULL CHECK(discount_minor>=0),
  total_minor INTEGER NOT NULL CHECK(total_minor>=0),
  base_total_minor INTEGER NOT NULL CHECK(base_total_minor>=0),
  issued_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  issued_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  due_at_utc TEXT,
  version INTEGER NOT NULL DEFAULT 1 CHECK(version>=1)
);
CREATE INDEX IF NOT EXISTS ix_invoices_customer_time ON invoices(customer_id,issued_at_utc DESC);
CREATE TABLE IF NOT EXISTS invoice_lines (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  invoice_id TEXT NOT NULL REFERENCES invoices(id) ON DELETE RESTRICT,
  inventory_item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
  sku_snapshot TEXT NOT NULL,
  name_snapshot TEXT NOT NULL,
  quantity INTEGER NOT NULL CHECK(quantity>0),
  unit_price_minor INTEGER NOT NULL CHECK(unit_price_minor>=0),
  unit_cost_minor INTEGER NOT NULL CHECK(unit_cost_minor>=0),
  line_total_minor INTEGER NOT NULL CHECK(line_total_minor>=0),
  base_line_total_minor INTEGER NOT NULL CHECK(base_line_total_minor>=0)
);
CREATE INDEX IF NOT EXISTS ix_invoice_lines_invoice ON invoice_lines(invoice_id);
CREATE TRIGGER IF NOT EXISTS trg_invoice_immutable_update BEFORE UPDATE ON invoices
WHEN OLD.status IN ('issued','credited')
BEGIN SELECT RAISE(ABORT,'issued_invoice_is_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_invoice_immutable_delete BEFORE DELETE ON invoices
BEGIN SELECT RAISE(ABORT,'invoices_are_retained'); END;
CREATE TRIGGER IF NOT EXISTS trg_invoice_line_insert_draft BEFORE INSERT ON invoice_lines WHEN (SELECT status FROM invoices WHERE id=NEW.invoice_id)<>'draft' BEGIN SELECT RAISE(ABORT,'invoice_is_not_draft'); END;
CREATE TRIGGER IF NOT EXISTS trg_invoice_line_immutable_update BEFORE UPDATE ON invoice_lines
BEGIN SELECT RAISE(ABORT,'invoice_lines_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_invoice_line_immutable_delete BEFORE DELETE ON invoice_lines
BEGIN SELECT RAISE(ABORT,'invoice_lines_are_immutable'); END;

CREATE TABLE IF NOT EXISTS payments (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  operation_uuid TEXT NOT NULL UNIQUE CHECK(length(operation_uuid) BETWEEN 16 AND 80),
  payment_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  customer_id TEXT REFERENCES customers(id) ON DELETE RESTRICT,
  currency_code TEXT NOT NULL CHECK(currency_code IN ('DZD','EUR','USD')),
  fx_rate_micros INTEGER NOT NULL CHECK(fx_rate_micros>0),
  amount_minor INTEGER NOT NULL CHECK(amount_minor>0),
  base_amount_minor INTEGER NOT NULL CHECK(base_amount_minor>0),
  method TEXT NOT NULL CHECK(method IN ('cash','bank_transfer','card','mobile','other')),
  reference_text TEXT CHECK(reference_text IS NULL OR length(reference_text)<=160),
  cash_session_id TEXT REFERENCES cash_register_sessions(id) ON DELETE RESTRICT,
  status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','posted','partially_refunded','refunded')),
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  CHECK((method='cash' AND cash_session_id IS NOT NULL) OR (method<>'cash' AND cash_session_id IS NULL))
);
CREATE INDEX IF NOT EXISTS ix_payments_customer_time ON payments(customer_id,created_at_utc DESC);
CREATE TABLE IF NOT EXISTS payment_allocations (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  payment_id TEXT NOT NULL REFERENCES payments(id) ON DELETE RESTRICT,
  invoice_id TEXT NOT NULL REFERENCES invoices(id) ON DELETE RESTRICT,
  amount_base_minor INTEGER NOT NULL CHECK(amount_base_minor>0),
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE(payment_id,invoice_id)
);
CREATE INDEX IF NOT EXISTS ix_payment_allocations_invoice ON payment_allocations(invoice_id);
CREATE TRIGGER IF NOT EXISTS trg_payment_allocation_insert_draft BEFORE INSERT ON payment_allocations WHEN (SELECT status FROM payments WHERE id=NEW.payment_id)<>'draft' BEGIN SELECT RAISE(ABORT,'payment_is_not_draft'); END;
CREATE TRIGGER IF NOT EXISTS trg_payment_allocation_customer_match BEFORE INSERT ON payment_allocations
BEGIN
 SELECT CASE WHEN (SELECT customer_id FROM payments WHERE id=NEW.payment_id) IS NOT (SELECT customer_id FROM invoices WHERE id=NEW.invoice_id) THEN RAISE(ABORT,'payment_customer_mismatch') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_payment_allocation_invoice_limit BEFORE INSERT ON payment_allocations
BEGIN
 SELECT CASE WHEN NEW.amount_base_minor > (SELECT base_total_minor-COALESCE((SELECT SUM(amount_base_minor) FROM payment_allocations WHERE invoice_id=NEW.invoice_id),0) FROM invoices WHERE id=NEW.invoice_id) THEN RAISE(ABORT,'invoice_overpayment') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_payment_allocation_payment_limit BEFORE INSERT ON payment_allocations
BEGIN
 SELECT CASE WHEN NEW.amount_base_minor > (SELECT base_amount_minor-COALESCE((SELECT SUM(amount_base_minor) FROM payment_allocations WHERE payment_id=NEW.payment_id),0) FROM payments WHERE id=NEW.payment_id) THEN RAISE(ABORT,'payment_overallocation') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_payment_immutable_update BEFORE UPDATE ON payments
WHEN OLD.status IN ('posted','partially_refunded','refunded')
BEGIN SELECT RAISE(ABORT,'posted_payment_is_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_payment_immutable_delete BEFORE DELETE ON payments
BEGIN SELECT RAISE(ABORT,'payments_are_retained'); END;
CREATE TRIGGER IF NOT EXISTS trg_payment_alloc_immutable_update BEFORE UPDATE ON payment_allocations
BEGIN SELECT RAISE(ABORT,'payment_allocations_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_payment_alloc_immutable_delete BEFORE DELETE ON payment_allocations
BEGIN SELECT RAISE(ABORT,'payment_allocations_are_immutable'); END;

CREATE TABLE IF NOT EXISTS credit_notes (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  credit_note_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  invoice_id TEXT NOT NULL REFERENCES invoices(id) ON DELETE RESTRICT,
  customer_id TEXT REFERENCES customers(id) ON DELETE RESTRICT,
  reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 1 AND 500),
  amount_minor INTEGER NOT NULL CHECK(amount_minor>0),
  base_amount_minor INTEGER NOT NULL CHECK(base_amount_minor>0),
  status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','posted')),
  restock INTEGER NOT NULL DEFAULT 0 CHECK(restock IN (0,1)),
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE IF NOT EXISTS credit_note_lines (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  credit_note_id TEXT NOT NULL REFERENCES credit_notes(id) ON DELETE RESTRICT,
  invoice_line_id TEXT NOT NULL REFERENCES invoice_lines(id) ON DELETE RESTRICT,
  quantity INTEGER NOT NULL CHECK(quantity>0),
  amount_minor INTEGER NOT NULL CHECK(amount_minor>0),
  base_amount_minor INTEGER NOT NULL CHECK(base_amount_minor>0)
);
CREATE TRIGGER IF NOT EXISTS trg_credit_note_line_insert_draft BEFORE INSERT ON credit_note_lines WHEN (SELECT status FROM credit_notes WHERE id=NEW.credit_note_id)<>'draft' BEGIN SELECT RAISE(ABORT,'credit_note_is_not_draft'); END;
CREATE TRIGGER IF NOT EXISTS trg_credit_note_quantity_limit BEFORE INSERT ON credit_note_lines BEGIN
 SELECT CASE WHEN NEW.quantity > (SELECT quantity-COALESCE((SELECT SUM(quantity) FROM credit_note_lines WHERE invoice_line_id=NEW.invoice_line_id),0) FROM invoice_lines WHERE id=NEW.invoice_line_id) THEN RAISE(ABORT,'credit_note_quantity_exceeded') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_payment_allocation_credit_note_limit BEFORE INSERT ON payment_allocations
BEGIN
 SELECT CASE WHEN NEW.amount_base_minor > (SELECT base_total_minor-COALESCE((SELECT SUM(amount_base_minor) FROM payment_allocations WHERE invoice_id=NEW.invoice_id),0)-COALESCE((SELECT SUM(base_amount_minor) FROM credit_notes WHERE invoice_id=NEW.invoice_id),0) FROM invoices WHERE id=NEW.invoice_id) THEN RAISE(ABORT,'invoice_credit_overpayment') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_credit_note_immutable_update BEFORE UPDATE ON credit_notes WHEN OLD.status='posted'
BEGIN SELECT RAISE(ABORT,'credit_notes_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_credit_note_immutable_delete BEFORE DELETE ON credit_notes
BEGIN SELECT RAISE(ABORT,'credit_notes_are_retained'); END;
CREATE TRIGGER IF NOT EXISTS trg_credit_note_lines_immutable_update BEFORE UPDATE ON credit_note_lines
BEGIN SELECT RAISE(ABORT,'credit_note_lines_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_credit_note_lines_immutable_delete BEFORE DELETE ON credit_note_lines
BEGIN SELECT RAISE(ABORT,'credit_note_lines_are_retained'); END;

CREATE TABLE IF NOT EXISTS payment_refunds (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  refund_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  payment_id TEXT NOT NULL REFERENCES payments(id) ON DELETE RESTRICT,
  amount_base_minor INTEGER NOT NULL CHECK(amount_base_minor>0),
  method TEXT NOT NULL CHECK(method IN ('cash','bank_transfer','card','mobile','other')),
  cash_session_id TEXT REFERENCES cash_register_sessions(id) ON DELETE RESTRICT,
  reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 1 AND 500),
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  CHECK((method='cash' AND cash_session_id IS NOT NULL) OR (method<>'cash' AND cash_session_id IS NULL))
);
CREATE TRIGGER IF NOT EXISTS trg_payment_refund_limit BEFORE INSERT ON payment_refunds BEGIN SELECT CASE WHEN NEW.amount_base_minor > (SELECT base_amount_minor-COALESCE((SELECT SUM(amount_base_minor) FROM payment_refunds WHERE payment_id=NEW.payment_id),0) FROM payments WHERE id=NEW.payment_id) THEN RAISE(ABORT,'payment_refund_exceeded'); END; END;
CREATE TRIGGER IF NOT EXISTS trg_payment_refunds_immutable_update BEFORE UPDATE ON payment_refunds
BEGIN SELECT RAISE(ABORT,'payment_refunds_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_payment_refunds_immutable_delete BEFORE DELETE ON payment_refunds
BEGIN SELECT RAISE(ABORT,'payment_refunds_are_retained'); END;

CREATE TABLE IF NOT EXISTS expenses (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  operation_uuid TEXT NOT NULL UNIQUE CHECK(length(operation_uuid) BETWEEN 16 AND 80),
  expense_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  category TEXT NOT NULL CHECK(length(trim(category)) BETWEEN 1 AND 80),
  description TEXT NOT NULL CHECK(length(trim(description)) BETWEEN 1 AND 500),
  amount_minor INTEGER NOT NULL CHECK(amount_minor>0),
  method TEXT NOT NULL CHECK(method IN ('cash','bank_transfer','card','mobile','other')),
  cash_session_id TEXT REFERENCES cash_register_sessions(id) ON DELETE RESTRICT,
  reference_text TEXT CHECK(reference_text IS NULL OR length(reference_text)<=160),
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  CHECK((method='cash' AND cash_session_id IS NOT NULL) OR (method<>'cash' AND cash_session_id IS NULL))
);
CREATE TRIGGER IF NOT EXISTS trg_expenses_immutable_update BEFORE UPDATE ON expenses
BEGIN SELECT RAISE(ABORT,'expenses_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_expenses_immutable_delete BEFORE DELETE ON expenses
BEGIN SELECT RAISE(ABORT,'expenses_are_retained'); END;

CREATE TABLE IF NOT EXISTS supplier_bills (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  bill_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  supplier_id TEXT NOT NULL REFERENCES suppliers(id) ON DELETE RESTRICT,
  purchase_order_id TEXT REFERENCES purchase_orders(id) ON DELETE RESTRICT,
  currency_code TEXT NOT NULL CHECK(currency_code IN ('DZD','EUR','USD')),
  fx_rate_micros INTEGER NOT NULL CHECK(fx_rate_micros>0),
  total_minor INTEGER NOT NULL CHECK(total_minor>0),
  base_total_minor INTEGER NOT NULL CHECK(base_total_minor>0),
  due_at_utc TEXT,
  status TEXT NOT NULL DEFAULT 'issued' CHECK(status IN ('issued','partially_paid','paid','cancelled')),
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS ix_supplier_bills_supplier ON supplier_bills(supplier_id,status,due_at_utc);
CREATE TABLE IF NOT EXISTS supplier_bill_lines (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  bill_id TEXT NOT NULL REFERENCES supplier_bills(id) ON DELETE RESTRICT,
  description TEXT NOT NULL CHECK(length(trim(description)) BETWEEN 1 AND 240),
  amount_minor INTEGER NOT NULL CHECK(amount_minor>0)
);
CREATE TABLE IF NOT EXISTS supplier_payments (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  operation_uuid TEXT NOT NULL UNIQUE CHECK(length(operation_uuid) BETWEEN 16 AND 80),
  payment_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  supplier_id TEXT NOT NULL REFERENCES suppliers(id) ON DELETE RESTRICT,
  amount_base_minor INTEGER NOT NULL CHECK(amount_base_minor>0),
  method TEXT NOT NULL CHECK(method IN ('cash','bank_transfer','card','mobile','other')),
  reference_text TEXT CHECK(reference_text IS NULL OR length(reference_text)<=160),
  cash_session_id TEXT REFERENCES cash_register_sessions(id) ON DELETE RESTRICT,
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  CHECK((method='cash' AND cash_session_id IS NOT NULL) OR (method<>'cash' AND cash_session_id IS NULL))
);
CREATE TABLE IF NOT EXISTS supplier_payment_allocations (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  supplier_payment_id TEXT NOT NULL REFERENCES supplier_payments(id) ON DELETE RESTRICT,
  supplier_bill_id TEXT NOT NULL REFERENCES supplier_bills(id) ON DELETE RESTRICT,
  amount_base_minor INTEGER NOT NULL CHECK(amount_base_minor>0),
  UNIQUE(supplier_payment_id,supplier_bill_id)
);

CREATE TABLE IF NOT EXISTS bank_transactions (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  transaction_number TEXT NOT NULL UNIQUE COLLATE NOCASE,
  direction TEXT NOT NULL CHECK(direction IN ('in','out')),
  amount_minor INTEGER NOT NULL CHECK(amount_minor>0),
  description TEXT NOT NULL CHECK(length(trim(description)) BETWEEN 1 AND 500),
  reference_text TEXT CHECK(reference_text IS NULL OR length(reference_text)<=160),
  created_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE IF NOT EXISTS daily_closings (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
  closing_date TEXT NOT NULL UNIQUE,
  from_utc TEXT NOT NULL,
  to_utc TEXT NOT NULL,
  sales_base_minor INTEGER NOT NULL CHECK(sales_base_minor>=0),
  payments_base_minor INTEGER NOT NULL CHECK(payments_base_minor>=0),
  refunds_base_minor INTEGER NOT NULL CHECK(refunds_base_minor>=0),
  expenses_base_minor INTEGER NOT NULL CHECK(expenses_base_minor>=0),
  receivables_base_minor INTEGER NOT NULL CHECK(receivables_base_minor>=0),
  payables_base_minor INTEGER NOT NULL CHECK(payables_base_minor>=0),
  closed_by_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
  created_at_utc TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TRIGGER IF NOT EXISTS trg_daily_closings_immutable_update BEFORE UPDATE ON daily_closings
BEGIN SELECT RAISE(ABORT,'daily_closings_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_daily_closings_immutable_delete BEFORE DELETE ON daily_closings
BEGIN SELECT RAISE(ABORT,'daily_closings_are_retained'); END;

INSERT OR IGNORE INTO permissions(id,code,module,action,description_key) VALUES
('10000000-0000-4000-8000-000000000026','expenses.manage','expenses','manage','permissions.expenses.manage'),
('10000000-0000-4000-8000-000000000027','supplier_payables.read','supplier_payables','read','permissions.supplier_payables.read'),
('10000000-0000-4000-8000-000000000028','supplier_payables.manage','supplier_payables','manage','permissions.supplier_payables.manage'),
('10000000-0000-4000-8000-000000000029','fx.manage','fx','manage','permissions.fx.manage'),
('10000000-0000-4000-8000-000000000030','cash.read','cash','read','permissions.cash.read');
INSERT OR IGNORE INTO role_permissions(role_id,permission_id)
SELECT '00000000-0000-4000-8000-000000000001',id FROM permissions
WHERE code IN ('expenses.manage','supplier_payables.read','supplier_payables.manage','fx.manage','cash.read');
INSERT OR IGNORE INTO role_permissions(role_id,permission_id)
SELECT '00000000-0000-4000-8000-000000000002',id FROM permissions
WHERE code IN ('expenses.manage','supplier_payables.read','supplier_payables.manage','cash.read','fx.manage');
INSERT OR IGNORE INTO role_permissions(role_id,permission_id)
SELECT '00000000-0000-4000-8000-000000000005',id FROM permissions WHERE code IN ('cash.read','inventory.read');
INSERT OR IGNORE INTO role_permissions(role_id,permission_id)
SELECT '00000000-0000-4000-8000-000000000007',id FROM permissions
WHERE code IN ('supplier_payables.read','cash.read');


-- Financial source records and cash evidence are retained. Mutations use reversals/new records.
CREATE TRIGGER IF NOT EXISTS trg_cash_tx_open_session BEFORE INSERT ON cash_register_transactions
WHEN (SELECT status FROM cash_register_sessions WHERE id=NEW.session_id)<>'open'
BEGIN SELECT RAISE(ABORT,'cash_register_session_closed'); END;
CREATE TRIGGER IF NOT EXISTS trg_cash_tx_no_update BEFORE UPDATE ON cash_register_transactions
BEGIN SELECT RAISE(ABORT,'cash_register_transactions_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_cash_tx_no_delete BEFORE DELETE ON cash_register_transactions
BEGIN SELECT RAISE(ABORT,'cash_register_transactions_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_payment_allocation_supplier_match BEFORE INSERT ON supplier_payment_allocations
BEGIN
 SELECT CASE WHEN (SELECT supplier_id FROM supplier_payments WHERE id=NEW.supplier_payment_id) IS NOT (SELECT supplier_id FROM supplier_bills WHERE id=NEW.supplier_bill_id) THEN RAISE(ABORT,'supplier_payment_mismatch') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_payment_allocation_bill_limit BEFORE INSERT ON supplier_payment_allocations
BEGIN
 SELECT CASE WHEN NEW.amount_base_minor > (SELECT base_total_minor-COALESCE((SELECT SUM(amount_base_minor) FROM supplier_payment_allocations WHERE supplier_bill_id=NEW.supplier_bill_id),0) FROM supplier_bills WHERE id=NEW.supplier_bill_id) THEN RAISE(ABORT,'supplier_bill_overpayment') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_payment_allocation_payment_limit BEFORE INSERT ON supplier_payment_allocations
BEGIN
 SELECT CASE WHEN NEW.amount_base_minor > (SELECT amount_base_minor-COALESCE((SELECT SUM(amount_base_minor) FROM supplier_payment_allocations WHERE supplier_payment_id=NEW.supplier_payment_id),0) FROM supplier_payments WHERE id=NEW.supplier_payment_id) THEN RAISE(ABORT,'supplier_payment_overallocation') END;
END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_payment_alloc_no_update BEFORE UPDATE ON supplier_payment_allocations
BEGIN SELECT RAISE(ABORT,'supplier_payment_allocations_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_payment_alloc_no_delete BEFORE DELETE ON supplier_payment_allocations
BEGIN SELECT RAISE(ABORT,'supplier_payment_allocations_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_bank_tx_no_update BEFORE UPDATE ON bank_transactions
BEGIN SELECT RAISE(ABORT,'bank_transactions_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_bank_tx_no_delete BEFORE DELETE ON bank_transactions
BEGIN SELECT RAISE(ABORT,'bank_transactions_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_bill_no_delete BEFORE DELETE ON supplier_bills
BEGIN SELECT RAISE(ABORT,'supplier_bills_are_retained'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_bill_line_no_update BEFORE UPDATE ON supplier_bill_lines
BEGIN SELECT RAISE(ABORT,'supplier_bill_lines_are_immutable'); END;
CREATE TRIGGER IF NOT EXISTS trg_supplier_bill_line_no_delete BEFORE DELETE ON supplier_bill_lines
BEGIN SELECT RAISE(ABORT,'supplier_bill_lines_are_immutable'); END;

UPDATE app_info SET schema_version=10 WHERE id=1;
