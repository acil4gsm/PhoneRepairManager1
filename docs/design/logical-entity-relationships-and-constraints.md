# V1.0 Logical Entity Relationships and Constraint Catalogue

**Status:** Review artifact only — not SQL and not authorization to modify the database.
**Parent review:** `docs/design/ux-localization-and-logical-schema-review.md`
**Purpose:** Convert the approved business workflows into reviewable entity relationships and integrity rules before a migration proposal is drafted.

## 1. Relationship conventions

- Every entity has a stable opaque primary key. Human-readable identifiers (repair ticket, sale number, invoice number, SKU) are separate and have their own uniqueness scope.
- Use restrictive foreign-key behavior for posted financial, stock, audit, issued-document and historical workflow records.
- Use explicit archive/deactivate state for master data referenced by history.
- A nullable foreign key is allowed only where the workflow genuinely permits an unlinked record (for example, walk-in sale without a customer).
- Child records that form an issued/posted snapshot are immutable after posting. Corrections are represented by linked reversal or superseding records.
- Cross-context writes occur through application services in a single database transaction; the frontend never coordinates multi-table persistence itself.

## 2. Identity and authorization relationships

| Parent | Child | Cardinality | Rule |
|---|---|---:|---|
| users | user_roles | 1:N | A user can have multiple role assignments. |
| roles | user_roles | 1:N | A role can be assigned to many users. |
| roles | role_permissions | 1:N | Role permissions are static catalog keys. |
| permissions | role_permissions | 1:N | Same permission may belong to multiple roles. |
| users | sessions | 1:N | Store only token hashes; revoke sessions on security changes. |
| client_instances | sessions | 1:N | LAN sessions are attributable to a paired client. |
| users | audit_events | 1:N | Actor reference may be nullable only for system/bootstrap events; preserve actor snapshot. |
| users | user_roles (grantor/revoker) | 1:N | Grant and revoke actors must be attributable. |

**Constraints to decide and test**
- Username uniqueness after deterministic normalization and case-folding.
- One protected Super Admin identity. Do not rely on a UI flag alone; prevent delete, disable, demotion and removal of required role through all supported service paths.
- Prevent self-grant and privilege escalation according to an explicit role-administration policy.
- Session token hash unique; expiry must be after creation; revoked sessions cannot become active again.
- Permission keys unique and versioned as application constants. Unknown permission keys fail closed.
- Decide whether role deletion is prohibited after assignment or requires explicit reassignment and audit.

## 3. Customer, device and repair relationships

| Parent | Child | Cardinality | Rule |
|---|---|---:|---|
| customers | customer_contacts | 1:N | Contact records have type, normalized value and preferred marker. |
| customers | customer_devices | 1:N | A device may be unassigned for walk-in intake if policy allows. |
| customers | repair_tickets | 1:N | Ticket keeps a customer snapshot for historical output. |
| customer_devices | repair_tickets | 1:N | Ticket stores device snapshot; device may have many repairs over time. |
| repair_tickets | repair_quote_revisions | 1:N | Revisions are append-only and monotonically numbered per ticket. |
| repair_quote_revisions | repair_quote_lines | 1:N | Each quote line belongs to exactly one revision. |
| repair_quote_revisions | repair_approvals | 1:N | Approval binds to exact revision identity and content hash. |
| repair_tickets | repair_status_events | 1:N | State history is append-only. |
| repair_tickets | repair_work_logs | 1:N | Work log entries are attributable to employee and timestamp. |
| repair_tickets | repair_quality_checks | 1:N | Checklist definition/version and result are preserved. |
| repair_tickets | repair_handover_events | 1:N | Delivery/handover is an event, not just a mutable flag. |
| repair_tickets | repair_part_reservations | 1:N | Reservations are distinct from actual consumption. |
| repair_tickets | repair_part_consumptions | 1:N | Each consumption links to a posted stock movement. |
| repair_tickets | repair_attachments | 1:N | Store controlled object identifier and metadata, not arbitrary path. |

**Constraints to decide and test**
- Ticket number unique within the shop and never reused.
- Quote revision number unique per ticket; accepted approval must reference an existing revision and exact hash.
- A new material quote revision invalidates the prior approval for further work.
- Status event records old/new state, actor, UTC time, reason and correlation ID.
- Optimistic version increments on each state-changing command.
- Customer/device deletion must not cascade into repair history. Decide retention/anonymization behavior for privacy requests.
- Serial/IMEI should be optional, minimized, access-restricted and not globally unique unless the business policy and data quality justify it.
- Attachment metadata must include content type, size, hash, creation actor and controlled storage key; enforce size/type allowlists and backup policy.

## 4. Catalog, inventory and purchasing relationships

| Parent | Child | Cardinality | Rule |
|---|---|---:|---|
| product_categories | products | 1:N | Category deactivation does not delete products. |
| products | product_barcodes | 1:N | A barcode maps to a defined product or serial unit. |
| products | product_compatibilities | 1:N | Compatibility is descriptive metadata, not stock identity. |
| products | product_serial_units | 1:N | Only serial-tracked product classes use per-unit records. |
| stock_locations | stock_movements | 1:N | Movement has explicit from/to location where relevant. |
| products | stock_movements | 1:N | Quantity is expressed in product base unit. |
| products | stock_reservations | 1:N | Reservation is a temporary allocation, not an issue. |
| stock_count_sessions | stock_count_lines | 1:N | Count lines reference product and optional serial unit. |
| suppliers | purchase_orders | 1:N | Purchase order has supplier snapshot. |
| purchase_orders | purchase_order_lines | 1:N | Ordered quantity and cost are snapshots. |
| purchase_orders | goods_receipts | 1:N | Supports partial receipt. |
| goods_receipts | goods_receipt_lines | 1:N | Actual received quantity and discrepancies are recorded. |
| goods_receipt_lines | stock_movements | 1:N | Posted receipt creates linked receipt movements. |
| suppliers | supplier_returns | 1:N | Return references supplier and original receipt/order where possible. |
| repair_part_reservations | stock_reservations | 1:1 or 1:N | Final cardinality depends on split reservations. |
| repair_part_consumptions | stock_movements | 1:1 | Consumption must resolve to exactly one posted movement per posted line. |
| sale_lines | stock_movements | 1:N | Supports serial-specific issue and quantity movement records. |

**Constraints to decide and test**
- SKU unique within shop; barcode uniqueness scope must be explicit (shop-wide or per product type).
- Serial unit identifier uniqueness policy must account for manufacturer data errors and replacement boards.
- Quantity must be represented without binary floating point. Decide fixed scale/base unit per product; prohibit unit mismatch.
- Negative stock is prohibited by default. Any exception needs explicit permission, reason and concurrency-safe policy.
- Reservations cannot exceed available quantity; expired/released reservations do not count as available commitments.
- Stock movements cannot be updated/deleted after posting; reversals reference original movement and have equal/opposite quantity in the same unit.
- A stock count captures expected balance at a defined snapshot/version; count variance posting creates adjustment movements.
- Goods receipt posting and stock movement creation are atomic; a purchase order alone never increases on-hand.
- Supplier return and customer return must preserve condition/disposition (sellable, quarantine, repair, scrap).
- Define whether location is mandatory in V1 (single shop can still have multiple shelves/bins) and whether inter-location transfer is in scope.

## 5. Sales, payments, cash and issued documents

| Parent | Child | Cardinality | Rule |
|---|---|---:|---|
| sales | sale_lines | 1:N | Posted line snapshots are immutable. |
| sales | payments/payment_allocations | 1:N | Supports split tender and allocation. |
| sales | sale_events | 1:N | Draft/post/void lifecycle history. |
| sales | refunds | 1:N | Partial and full refunds reference original sale. |
| refunds | refund_lines | 1:N | Return quantities/amounts do not exceed refundable balance. |
| payments | payment_allocations | 1:N | Allocation sum cannot exceed payment amount. |
| cash_sessions | cash_movements | 1:N | Cash tenders/refunds/paid-in/out are explicit. |
| cash_sessions | cash_counts | 1:N | Preserve each close/recount event. |
| document_series | issued_documents | 1:N | Sequence uniqueness within series and effective period. |
| sales | issued_documents | 0:N | One sale may have receipt/invoice/credit documents as policy allows. |
| repair_tickets | issued_documents | 0:N | Estimates, repair receipts and credit notes link to repair. |
| issued_documents | issued_document_lines | 1:N | Snapshot lines reproduce issued output. |
| issued_documents | document_events | 1:N | Issue/void/reprint events are attributable. |

**Constraints to decide and test**
- Monetary amounts use integer minor units with currency code. No REAL/float.
- Payment allocation must not exceed the captured payment; refund allocation must not exceed refundable paid amount after prior refunds.
- Posted sale total equals its immutable line/tax/discount calculation under the approved rounding policy.
- Sale post is atomic across sale, lines, stock movements, payments/allocations, document number, cash ledger and audit event.
- Document number allocation is serialized transactionally; failed posting must not publish a number as issued. Decide whether sequence gaps are permitted and legally acceptable.
- Issued number is never reused, including voided documents.
- Cash session close computes expected cash from movements; counted cash and variance are separate facts.
- A card/bank transfer tender never changes physical drawer cash.
- Define whether a cash session is per employee, terminal, drawer or combined terminal; this affects uniqueness and concurrent-close constraints.
- A printer failure after posting must not roll back a committed sale or encourage a duplicate sale; reprint from immutable snapshot.

## 6. Platform and cross-cutting relationships

| Parent | Child | Cardinality | Rule |
|---|---|---:|---|
| users | idempotency_records | 1:N | Scope by actor/client/operation and request hash. |
| client_instances | idempotency_records | 1:N | A client retry must return original outcome. |
| audit_events | related business entity | N:1 logical | Use target type + stable target ID; avoid unsafe polymorphic FK assumptions. |
| backup_catalog | backup metadata | 1:N | Catalog stores metadata only, never recovery secret. |
| shop_settings | setting revisions | 1:N optional | Security-critical settings need typed validation and audit. |

**Constraints to decide and test**
- Idempotency unique key scope: (client identity, actor, operation, idempotency key) or a rigorously justified equivalent.
- Same key + same canonical request hash returns original result; same key + different hash is a conflict.
- Retention must exceed the maximum supported retry window and be documented.
- Audit target polymorphism cannot rely on a conventional foreign key. Preserve immutable target type/ID and validate target existence at event creation; define integrity-chain strategy.
- Audit actor deletion must not destroy attribution. Preserve actor snapshot or prevent deleting referenced users.
- Backup metadata records format version, creation time, app/schema version, encrypted size, checksum/manifest and verification result, never password/key.
- No secret, full credential, raw token or unnecessary device identifier in logs/audit.

## 7. Delete and lifecycle policy matrix

| Data class | Hard delete | Preferred lifecycle |
|---|---|---|
| Users with historical activity | No | Disable/archive; preserve actor attribution. |
| Roles assigned or audited | Avoid | Retire role after reassignment; preserve history. |
| Products referenced by transactions | No | Discontinue/archive. |
| Customers/devices | Policy-dependent | Restrict access, anonymize eligible fields only after retention review; preserve transaction snapshots where required. |
| Draft repair/sale/order | Yes, controlled | Delete or cancel only before posting; audit destructive action. |
| Posted repair/stock/sale/payment | No | Append cancellation/reversal/correction events. |
| Issued invoice/receipt | No | Void/credit event; number remains consumed. |
| Stock movement | No | Compensating movement. |
| Audit event | No ordinary deletion | Retention/secure archival governed by explicit policy. |
| Backup catalog entry | Only after backup lifecycle policy | Deletion must not imply payload deletion unless confirmed and logged. |

## 8. Transaction boundary catalogue

Each command below must validate authorization, expected entity version, business preconditions and idempotency within the service operation. Database transaction must remain short; no network calls, printer I/O or user interaction while a transaction is open.

| Command | Atomic records/effects |
|---|---|
| Create repair intake | Ticket, initial status event, audit event, optional customer/device updates. |
| Issue quote revision | Revision, lines, audit event. |
| Record customer approval | Approval bound to revision/hash, audit event. |
| Consume repair part | Consumption, stock movement, balance projection, ticket/work event, audit event. |
| Receive purchase goods | Receipt, receipt lines, serial units, stock movements, order received state, audit event. |
| Post sale | Sale, lines, stock movements, payment/allocation, document number/snapshot, cash movement, audit event. |
| Refund sale | Refund, refund lines, reversing payment allocation, stock disposition/movement, cash/bank effect, audit event. |
| Close cash session | Closing snapshot/count, computed variance, audit event; no rewriting source movements. |
| Post stock count | Count approval, adjustment movements, projection update, audit event. |
| Grant/revoke role | User-role change, session revocation if required, audit event. |
| Pair/revoke client | Client identity state, credential/certificate metadata, audit event. |

## 9. Index and query-plan review checklist

Before final DDL, define concrete query examples and verify their query plans on representative data:
- Unique normalized username; user-role lookups; active session hash.
- Unique barcode lookup and SKU lookup.
- Repair queue by state, promised date and assigned technician.
- Customer search using privacy-conscious normalized keys.
- Ticket/document number exact lookup.
- Stock balance by product/location/unit and movement chronology.
- Source document -> movement lookup for sale/repair/receipt/refund.
- Purchase order status/date and supplier history.
- Cash session movement chronology and close summary.
- Issued document series/number.
- Audit chronology by actor, action, target and correlation ID.
- Idempotency lookup by full scope key.
Avoid speculative indexes on every field; measure write amplification and index size.

## 10. Review gates before turning this into SQL

1. Approve business policy decisions in the UX/schema review.
2. Produce a column-level data dictionary with sensitivity classification.
3. Resolve exact cardinalities marked as conditional above.
4. Produce ER diagram and FK/delete matrix.
5. Specify migration from bootstrap schema version 1 without editing the existing migration.
6. Define preflight backup, maintenance lock, transactional migration and recovery-by-restore.
7. Test fresh encrypted DB and upgrade fixtures using disposable databases only.
8. Obtain explicit migration/schema implementation approval before writing or running any migration.

**Current disposition:** logical review can continue. Business schema implementation remains blocked pending the above decisions and separate explicit approval.
