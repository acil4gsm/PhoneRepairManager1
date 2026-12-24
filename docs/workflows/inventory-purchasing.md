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

## Implemented V1.0 purchasing schema and lifecycle

The following additive migrations are implemented on this feature branch:
- `20261224000100_purchasing.sql`: suppliers, purchase orders and lines, goods receipts and lines, immutable-source uniqueness, and initial lifecycle guards.
- `20261224000200_purchasing_receipt_guard.sql`: permits receipt posting to advance received quantities while locking submitted commercial terms.
- `20261224000300_supplier_returns.sql`: supplier return documents and immutable lifecycle guards.
- `20261224000400_purchase_order_quantity_adjustment.sql`: permits safe quantity changes on open orders without altering product or cost snapshots.
- `20261224000500_purchasing_state_guards.sql`: database-enforced status transitions and submitted-order header locking.
- `20261224000600_purchase_receipt_trigger_fix.sql`: qualifies the purchase-order status in the receipt-line guard to avoid an ambiguous SQL column reference.

All changes are forward-only and additive. Existing migrations are not rewritten. Tests run against disposable in-memory SQLite; no production database or encryption key is used by CI.

### Implemented command and UI behavior
- Suppliers: create, search/list, edit with optimistic version checks, activate/deactivate; duplicate supplier codes are rejected case-insensitively.
- Purchase orders: create/edit drafts, place, list/filter, cancel draft or open orders, adjust outstanding quantity without dropping below received quantity.
- Goods receipts: create/edit/cancel drafts, multiple partial receipts, post once; posting atomically writes stock movements, updates received quantities and order/receipt status, and appends audit events.
- Supplier returns: create/edit/cancel drafts and post; posting atomically creates negative inventory movements and audit events, with database stock constraints preventing negative on-hand quantities.
- Referenced suppliers, products, purchase orders, receipts and returns are retained; posted source documents and stock movements are not rewritten.
- Backend permission checks are authoritative. UI controls are additionally gated by `purchasing.read`, `purchasing.manage`, `inventory.read` and `inventory.manage`.
- Arabic, English and French labels are included in the purchasing workspace.

### Explicit V1.0 exclusions
Reservations, transfers, serialised stock, stock-count approval, weighted-average valuation, tax/freight/discount allocation, and sale/repair consumption remain outside this implementation. POS sale and repair consumption movements must be integrated atomically with their respective workflows before being enabled. Supplier returns currently use a single inventory item line per document in the UI; the backend schema supports multiple lines, but the UI should not be represented as a multi-line return editor.

### Verification still required
A green frontend job alone is not sufficient for phase acceptance. Rust migration/integration tests, Clippy, and the Windows x64 desktop compile must all complete successfully on the current PR head. Then review the resulting test evidence and the final PR diff. This branch is not a production release and must not be merged to `main` without the user's separate approval.
