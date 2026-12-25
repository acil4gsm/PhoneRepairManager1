# Supplier invoice line matching and supplier credit-note design

Status: approved design with an initial runtime implementation on the isolated feature branch. Schema version 18 adds the supplier-credit asset account. The new runtime supports listing eligible matched bill lines, creating a draft supplier credit note, posting it, cancelling a draft, atomic AP/supplier-credit/inventory journal posting, audit events, and localized finance UI. This implementation remains subject to Rust/Windows CI and dedicated disposable-database integration acceptance; do not treat Phase 12 as closed yet.

## Existing behavior and verified limits

- Purchase orders and receipts have immutable line identities. Receipt lines reference purchase-order lines.
- Supplier bills are currently header-level documents with a total amount and optional purchase-order link. The current cap is aggregate posted receipt value; there is no supplier bill line table.
- Supplier returns currently contain item, quantity, and unit cost only. They are not linked to a purchase-order line, receipt line, or supplier bill.
- A posted receipt debits inventory (1200) and credits GRNI (2200).
- A linked supplier bill debits GRNI (2200) and credits AP (2000).
- A supplier return is currently allowed only against supplier-specific unbilled GRNI; it debits GRNI and credits inventory. It cannot correctly reverse an already recognized supplier payable.

## Target document relationships

Implement additive, immutable line-level provenance:

1. supplier_bill_lines
   - id, supplier_bill_id, purchase_order_line_id, purchase_receipt_line_id, inventory_item_id
   - SKU/name snapshots, invoiced quantity, unit cost, line net amount, and optional tax/discount fields only after the tax policy is approved.
   - Unique constraints prevent duplicate receipt-line allocation within one supplier bill and prevent cumulative invoiced quantity from exceeding the received quantity.
2. Supplier bill headers retain supplier, currency, exchange-rate snapshot, document number, invoice date/due date, status, and calculated totals. For line-matched bills, totals are derived from validated lines, never trusted from client input.
3. supplier_return_lines gain mandatory source provenance for newly created returns: purchase_order_line_id and purchase_receipt_line_id. Existing legacy rows remain nullable and are explicitly classified as legacy/unmatched; do not invent historical source links.
4. Introduce immutable supplier_credit_notes and supplier_credit_note_lines, linked to the original supplier_bill_id and the corresponding bill line / receipt line. A return after invoice recognition must be represented as a supplier credit note, not as an unbilled-GRNI reversal.

## Posting rules

### Supplier bill for received goods
- Validate supplier identity across PO, receipt, and bill.
- Validate every bill line points to a posted receipt line belonging to the selected PO and inventory item.
- Enforce cumulative invoiced quantity per receipt line <= received quantity, accounting for already posted bills and credit notes.
- Post Dr GRNI / Cr AP for the validated net amount.
- Do not debit inventory again.

### Return before supplier invoice
- Validate return line against a posted receipt line and PO line for the same supplier/item.
- Enforce cumulative returned quantity against received quantity less previously returned and invoiced/credited quantities, with a clear policy for whether unbilled returns are applied before bill matching.
- Post Dr GRNI / Cr Inventory only for the eligible unbilled portion.
- Reject a return that would exceed the supplier's remaining unbilled GRNI or available on-hand quantity.

### Return after supplier invoice
- Require a supplier credit note referencing the original posted bill and bill lines.
- Enforce cumulative credited quantity and amount <= invoiced quantity and amount less prior credit notes.
- Post Dr AP / Cr Inventory for the inventory value when goods are physically returned, with any variance/discount/tax treatment separated and explicitly approved. If the original payable has already been paid, the credit note creates supplier credit/receivable treatment rather than silently reducing cash or reopening a paid payment.
- Link inventory movement, credit note, source bill, journal entry, and audit event in one transaction.

## Migration and compatibility rules

- Add a new forward-only migration; never rewrite historical migrations.
- Preserve existing header-only supplier bills and returns as legacy/unmatched records. They remain visible and auditable but cannot be retroactively claimed as line matched.
- Do not fabricate bill-line allocations from aggregate totals.
- New line-matched posting APIs must reject mixed legacy and line-matched data where the provenance cannot be proven.
- Keep posted source documents, journal entries, and stock movements immutable. Corrections use explicit reversal/credit-note documents.
- All money uses checked integer minor-unit arithmetic. All quantities use the current integer quantity scale until fractional quantities are separately specified.
- Keep migrations and integration tests isolated to disposable encrypted test databases.

## Required tests before claiming completion

- Cross-supplier, cross-PO, cross-receipt, and wrong-item references are rejected.
- Partial receipts and multiple bills cannot invoice more than the received quantity.
- Duplicate line allocations and concurrent posting cannot over-invoice or over-credit.
- Pre-invoice return reduces eligible unbilled GRNI exactly once and prevents subsequent over-invoicing.
- Post-invoice return requires a credit note and reduces AP / creates supplier credit correctly.
- Paid and partially paid supplier bills retain correct payable/payment allocation invariants after credit notes.
- Over-return, over-credit, stale versions, duplicate posting, failed journal insert, and failed stock movement all roll back atomically.
- Legacy aggregate bills/returns remain readable and do not receive fabricated source-line relationships.
- UI exposes source PO/receipt/bill lines, remaining quantities, validation errors, and immutable posted-document history in Arabic, English, and French.

## Explicitly unresolved accounting policy

Tax/VAT, freight, landed-cost allocation, supplier discounts, currency/tax rounding, and statutory credit-note requirements remain outside this design until their policy is approved. Do not use placeholder tax values or infer jurisdictional compliance.


## Schema foundation now committed

The additive migration:
- Adds nullable PO-line, receipt-line, item, quantity, unit-cost, and base-amount provenance to existing supplier bill lines. Existing aggregate lines remain NULL/unmatched.
- Adds nullable PO/receipt/bill-line provenance to supplier return lines. Existing return rows remain untouched.
- Adds supplier credit-note headers and immutable source bill-line references.
- Adds supplier/item consistency checks and a cumulative posted-credit quantity ceiling.
- Advances schema version to 14 without rewriting any historical migration.

Important: this migration is only the data-model foundation. Existing application commands do not yet populate these fields or create/post supplier credit notes. Do not expose this as a completed user workflow until command-level transactional posting, AP/payment allocation treatment, UI, and integration tests are delivered and CI passes.


## Runtime implementation notes (feature branch)

- Supplier credit-note lines must reference exact `supplier_bill_lines.id` rows with recorded item, quantity, unit cost, and base amount provenance. Legacy aggregate bills without line provenance are intentionally excluded from the new picker.
- Draft creation snapshots the source item and receipt relationship, derives the credit amount from the original bill-line values, and does not accept client-supplied money or item cost.
- Posting revalidates source ownership, currency/FX snapshot, cumulative credited quantities and amounts, and source bill status in the database. It also verifies available on-hand stock before inserting append-only stock return movements.
- Posting is one transaction: debit AP up to the unpaid balance; debit supplier-credit asset account 1300 for any amount already paid; credit inventory; post a balanced journal; update bill settlement status; and write audit history.
- Existing supplier payment allocations are never rewritten. New supplier payments, payable balances, finance summaries, reports, and daily closing calculations subtract posted supplier credits.
- Drafts can be cancelled; posted notes, journal entries, and inventory movements remain immutable.
- Supplier credit held on account 1300 is recorded as an asset; automated application of that balance against future supplier bills or cash refunds is not part of this first lifecycle.
- The existing supplier-return workflow still lacks exact receipt-line provenance. That remains a separate three-way-matching acceptance gap; the credit-note workflow is not a substitute for fixing old or unmatched supplier returns.
- CI currently provides compilation, static checks, and contract-level UI tests. A dedicated Rust integration suite must still prove partial/full payment cases, concurrent draft posting, rollback on stock/journal failure, and credit-note lifecycle against disposable encrypted SQLite before this feature can be called fully accepted.
