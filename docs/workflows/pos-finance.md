# POS, Sales and Finance — V1.0

**Status:** Implemented and CI-verified on commit `a88593411c2f6be29cf460f0bf4121b159d3a6aa`: Rust tests, Clippy, frontend CI and Windows x64 Tauri compilation succeeded. The PR remains open and unmerged. This document describes the implemented subset; it is not a claim of statutory-accounting or tax compliance.

## Implemented workflows

### Point of sale and invoices
- POS catalog lookup uses the inventory catalog and snapshots item name, SKU, quantity, unit price and unit cost into the invoice.
- Catalog prices are stored in DZD. POS invoices can be issued in DZD, EUR or USD when a corresponding historical exchange rate exists.
- Sale posting is transactional: validate available stock, create sale and invoice records, write immutable invoice lines, post inventory sale movements, and post the balanced accounting journal.
- Stock is deducted only when the sale is approved, not while items are merely in the cart.
- Invoice and invoice-line records are immutable after issue. Corrections use credit notes and compensating stock movements.

### Customer payments and balances
- Partial payments can be posted against an invoice; a payment can be allocated across multiple invoices through the backend.
- Customer advances/unallocated payments are supported and can later be allocated to matching customer invoices.
- Backend and database guards prevent cross-customer allocations, over-allocation, and invoice overpayment after credits.
- Payment refunds are linked to the original payment and cannot exceed the remaining refundable amount.
- Invoice balances are derived from issued totals, allocations and posted credit notes.

### Returns and credit notes
- Credit notes reference the original invoice lines and enforce cumulative returned quantities not exceeding sold quantities.
- Returned goods can be restocked or credited without returning them to available stock.
- Posting writes immutable credit-note records, stock movements when restocking, balanced journal entries and audit events.

### Cash register
- One primary register supports opening float, cash-in/cash-out transactions, expected cash calculation, optimistic-version closing and actual counted cash.
- Cash overages and shortages create immutable adjustment evidence and a balanced cash-over/short journal entry.
- Cash transactions are accepted only while the corresponding session is open; posted cash evidence cannot be edited or deleted.

### Expenses and supplier payables
- Expenses post to the expense account and the selected cash/bank account.
- Supplier bills retain currency and exchange-rate snapshots and post supplier payable journal entries.
- Supplier payments can be allocated across supplier bills; bill balances and statuses update atomically.
- Supplier payment allocations cannot exceed the supplier bill or the payment amount.

### Accounting ledger
- A seeded chart of accounts supports cash, bank, receivables, inventory, payables, customer advances, revenue, sales returns, COGS and expenses.
- Journal entries must contain at least two lines and balance before posting.
- Posted journal entries and lines are immutable. Corrections require a new compensating entry.
- Source type/source ID uniqueness prevents duplicate posting of the same source document.

### Bank reconciliation
- Bank transfers, card/mobile settlements, supplier payments, expenses and non-cash refunds create bank transaction records.
- Reconciliation records capture statement opening/closing balances and a period, and reconcile selected book transactions against the statement movement.
- The selected transaction movement must exactly match the statement movement before posting.
- A bank transaction can be reconciled only once; posted reconciliations and their items are immutable.
- V1.0 reconciliation is manual for one primary bank ledger; there is no automatic CSV/OFX statement import.

### Reports and daily closing
- Finance summary cards show sales, received payments, receivables, payables, expenses and refunds.
- Date-range reports show sales, credit notes, net sales, COGS, gross profit, received payments, refunds, expenses, supplier payments and net cash flow.
- Daily closing stores an immutable date-range snapshot and audit record.
- Receivable/payable figures in date-range reports are current outstanding balances, not reconstructed historical balances as of the report end date.

## Security and integrity
- Every command checks the relevant backend permission; UI gating is supplementary only.
- Money is stored as integer minor units. Foreign-currency transactions retain their applied FX rate.
- Financial source records and posted stock movements are append-only/immutable.
- Multi-record postings use a single database transaction so partial failures roll back.
- CI tests use disposable in-memory SQLite; no real shop database, keyring, encryption key or customer data is used.

## Verification coverage
- Migration tests cover journal balancing/immutability, invoice overpayment guards, bank statement movement matching, reconciliation item immutability and duplicate-clearing prevention.
- Purchasing and inventory tests cover supplier records, partial receipts, duplicate posting rejection, stock guards and supplier returns.
- Required CI for the current head must pass: Rust tests, Clippy, frontend checks/build and Windows x64 desktop compilation.

## Explicit V1.0 exclusions and production hardening
- Tax/VAT rules, fiscal/e-invoice integrations, jurisdiction-specific invoice numbering, and statutory accounting reports.
- Automated barcode-scanner workflow in POS (the inventory catalog retains SKU/barcode data; a dedicated POS scan/search interaction remains follow-up).
- Multiple bank accounts, automatic bank-statement import, partial/uncleared-item reconciliation and bank-fee matching.
- Supplier invoice three-way matching against purchase orders and receipts, goods-received-not-invoiced accruals, and supplier-return accounting credit-note linkage.
- Historical receivable/payable reconstruction by arbitrary past date; current balance figures are clearly separated from period activity.
- Inventory valuation methods beyond recorded cost snapshots, tax/freight/discount allocation, and advanced cost accounting.
- Multi-branch consolidation, accounting exports, fiscal-year closing and external accountant integrations.

These exclusions do not weaken the implemented transaction guards. They define work that must be completed or separately scoped before the product is marketed as a full accounting or statutory POS package.
