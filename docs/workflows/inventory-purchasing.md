# Inventory and Purchasing — V1.0 Design

**Status:** Core inventory and supplier-purchasing workflows are implemented on the MVP feature branch. Additive SQL migrations `20261224000100` through `20261224000600` extend the existing schema; all migration and command tests use disposable in-memory SQLite. This is not yet a production release.

## Implemented inventory foundation
- Inventory catalog backed by the existing `inventory_items` table: SKU, optional unique barcode, name, category, brand/compatibility metadata, reorder level, integer minor-unit cost and sale prices, active state, and optimistic versioning.
- Permission-checked, bounded inventory listing with search, category, low-stock, and inactive-item filters; create, update, activate/deactivate operations are audited.
- Append-only `inventory_movements` ledger. Insert triggers update the on-hand projection and version; database constraints reject negative stock. Movement creation and its audit event share a transaction.
- Implemented movement entry currently supports opening stock, purchase receipt entry, customer return, and manual adjustment. Sale and repair consumption are intentionally withheld until their POS/repair posting flows can create movements atomically.
- Frontend inventory and supplier/purchasing workspaces are connected to navigation and permission checks, with Arabic, English, and French UI.
- Supplier records support create, edit, activate/deactivate, search, bounded listing, optimistic version checks, and audit events.
- Purchase orders support draft creation/editing, multiple item lines, order placement, status tracking, cancellation, and safe ordered-quantity changes that cannot reduce ordered quantity below received quantity.
- Goods receipts support editable drafts, multiple partial receipts per order, posting, receipt history, and draft cancellation. Posting updates the immutable stock ledger, inventory balance projection, PO line received quantities, receipt status, and audit evidence in one transaction.
- Posted receipts and their lines are immutable. Each posted receipt line has a unique stock-movement source reference, preventing duplicate inventory posting. Over-receipt is rejected both by database triggers and transactional posting checks.
- Supplier returns support draft creation, posting, history, and draft cancellation. Posting records negative stock adjustments and audit evidence atomically; the database stock constraint prevents returning more than on-hand quantity.
- Automated tests cover migration compatibility, supplier/PO/receipt/return constraints, partial receipt posting, duplicate-post rejection, immutable documents, and stock guards.

## Not yet implemented
Reservations, transfers, serialised stock, stock-count approval workflows, weighted-average valuation, and cross-terminal sale/repair concurrency workflows remain future work. POS sale and repair consumption movements are intentionally withheld until those workflows can post their stock changes atomically. The design below contains target behavior beyond the implemented purchasing subset.

## Catalog
A product has stable identity, category, SKU, display name, optional compatibility, unit of measure, quantity precision, active/discontinued state and reorder metadata. Barcode values are unique within the shop where required. Serialised devices use per-unit identity; bulk accessories use quantity stock. Compatibility is advisory metadata.

## Stock and availability
Distinguish on-hand, reserved, available, damaged/quarantined and incoming quantities. The authoritative history is immutable stock movements. Balances are derived/cached projections and must be reconcilable. Negative stock is disallowed by default; any exception policy must be explicit, permission-controlled and audited.

## Movement types
Receipt, sale issue, repair consumption, customer return, supplier return, adjustment, transfer-out/in, reservation/release and reversal. Every posted movement has quantity/unit, source document, actor, timestamp, reason and reversal reference where applicable. Corrections are compensating movements, never edits to history.

## Purchasing
Supplier and purchase order -> submitted -> partially/fully received -> closed/cancelled. Receiving is separate from ordering. A goods receipt records actual quantities, condition, serials where applicable, cost basis and discrepancies. Posting receipt atomically creates stock movements and updates receipt status. Support partial deliveries and supplier returns.

## Costing and valuation
Choose and document one valuation method before finance reports are implemented. Recommended candidate: weighted average for ordinary stocked goods, with serialised high-value devices tracked individually. Preserve acquisition cost snapshots. Define freight, discounts, returns and damaged-stock treatment. Restrict cost/margin reports by permission.

## Reconciliation
Stock counts record count session, expected snapshot, counted quantity, variance and approval. Posting adjustments requires reason and permission; high-value variances may require second approval. Never overwrite a calculated balance silently. Discrepancy reports trace movements to source documents.

## Concurrency and scans
Use short transactions and re-check availability at posting. Two terminals competing for the last unit must not both succeed. Barcode scans resolve context but never post a sale or adjustment by themselves. Retries use idempotency keys.

## Acceptance tests
Partial receipt, over-receipt policy, duplicate receipt retry, serial uniqueness, concurrent last-unit sale, repair/sale competition, return-to-quarantine, transfer rollback, count variance approval, negative-stock rejection and ledger reconciliation.

## Proposed V1.0 purchasing data model — design only

This section is a design proposal. It does not create or authorize a database migration.

### Core records
- `suppliers`: stable UUID, unique normalized supplier code, display name, optional phone/email/address/tax reference/notes, active flag, created/updated timestamps and optimistic version. Deactivation is preferred to deletion once referenced by a purchase.
- `purchase_orders`: stable UUID and unique shop-readable PO number, required supplier, status (`draft`, `ordered`, `partially_received`, `received`, `cancelled`), order date, optional expected date and supplier reference, currency fixed to DZD for V1.0, notes, actor/timestamps and version.
- `purchase_order_lines`: PO reference, inventory item reference, ordered integer quantity, unit cost in DZD minor units, optional line note and stable line ordering. Snapshot the agreed unit cost on the line; later edits to the catalog cost must not rewrite an existing order.
- `goods_receipts`: stable UUID and unique receipt number, PO reference, status (`draft`, `posted`, `cancelled`), received timestamp, actor, notes and version.
- `goods_receipt_lines`: receipt reference, PO-line reference, received positive integer quantity, unit-cost snapshot and optional discrepancy note. A receipt may include only lines from its own PO.

### Posting and lifecycle invariants
- Draft orders and receipts are editable with optimistic version checks; posted receipt contents are immutable. Once any quantity has been received for a PO line, its product and unit-cost snapshot cannot be changed; its ordered quantity may only be increased or reduced to a value not below the already received total.
- Receiving is separate from ordering. A PO may have multiple receipts. The default V1.0 policy rejects quantities that would exceed the outstanding ordered quantity; no silent over-receipt. Cancelling a PO after partial receipt closes only the outstanding balance and preserves all posted receipts; a fully received PO cannot be cancelled.
- A receipt may contain at most one line per PO line; separate receipts represent later partial deliveries. Posting a receipt is one transaction: validate the PO/receipt state and outstanding quantities, append one `purchase` inventory movement per receipt line, set each movement's `unit_cost_minor` to the receipt-line cost and reference it to that receipt line, write audit evidence, and update the PO's received/partially-received status. A posted receipt is final; cancellation is allowed only while draft. Corrections after posting require compensating movements and an auditable correction record.
- Enforce uniqueness for normalized supplier codes and PO/receipt numbers, one receipt line per PO line within a receipt, and a unique stock-movement source reference for each posted receipt line. These database constraints (or an equivalent database-enforced idempotency key) prevent a retry from adding stock twice. A failed post leaves no movements, audit success event or partial quantity changes.
- Receipt posting never updates or deletes prior movement rows. Corrections use a separately permission-checked reversal/adjustment workflow with an explicit reason and audit event.
- Supplier, PO, receipt and stock operations use `purchasing.read`, `purchasing.manage` and `inventory.read`/ `inventory.manage` checks at the backend command boundary; hiding controls in the UI is not authorization.
- Foreign keys use restrictive deletion for referenced suppliers, products, orders and receipts. Historical purchasing documents remain readable after a supplier is deactivated.
- All money is stored as non-negative integer minor units; quantities are integers; timestamps are UTC; identifiers are UUIDs. No floating-point money.

### Acceptance tests before enabling the feature
- Create/edit/deactivate supplier; reject duplicate normalized supplier codes.
- Create a PO with multiple items; validate positive quantities and non-negative costs.
- Record two partial receipts and verify PO state and stock after each.
- Reject over-receipt, wrong-PO receipt lines, inactive/unknown products and stale versions.
- Post the same receipt twice (including retry after simulated interruption) and prove stock and audit evidence are not duplicated.
- Force a failure midway through posting and prove the entire transaction rolls back.
- Verify immutable posted receipt lines and append-only stock movements.
- Verify a read-only user can inspect permitted records but cannot create, edit, cancel or post.
- Verify all UI labels, validation errors and status transitions in Arabic, English and French, including RTL.

Implementation remains blocked on separate approval for a new forward-only migration. The existing schema and real databases must remain untouched until that approval is explicit.
