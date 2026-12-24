# Inventory and Purchasing — V1.0 Design

**Status:** Partial V1.0 inventory foundation implemented; supplier purchasing and advanced stock workflows remain design-only. No new migration was introduced for the implemented subset.

## Implemented inventory foundation
- Inventory catalog backed by the existing `inventory_items` table: SKU, optional unique barcode, name, category, brand/compatibility metadata, reorder level, integer minor-unit cost and sale prices, active state, and optimistic versioning.
- Permission-checked, bounded inventory listing with search, category, low-stock, and inactive-item filters; create, update, activate/deactivate operations are audited.
- Append-only `inventory_movements` ledger. Insert triggers update the on-hand projection and version; database constraints reject negative stock. Movement creation and its audit event share a transaction.
- Implemented movement entry currently supports opening stock, purchase receipt entry, customer return, and manual adjustment. Sale and repair consumption are intentionally withheld until their POS/repair posting flows can create movements atomically.
- Frontend inventory page is connected to the application navigation and inventory read/manage permissions, with Arabic, English, and French UI.
- Automated tests cover catalog creation/update/deactivation, movement history, audit events, permission/session checks, and rejection of a movement that would make stock negative.

## Not yet implemented
Supplier records, purchase orders, partial receiving, supplier returns, reservations, transfers, serialised stock, stock-count approval, weighted-average valuation, idempotency keys, and cross-terminal sale/repair concurrency workflows remain future work. The design below describes target behavior, not currently available functionality.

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
