# V1.0 UX, Localization and Logical Data-Model Review

**Status:** Design and review only. This document does not change application code, SQL, migrations, or any database.
**Repository baseline:** `main` at `fad079afebe517c2c2e350f8ffdcc1778e376162`.
**Reviewed implementation:** one `app_info` table (schema version 1), SQLCipher-backed SQLx pool, one read-only health command. No business-domain tables or business commands are currently implemented.

## 1. Review outcome and scope

The current physical schema is intentionally only a bootstrap shell. It is not yet a V1 business schema and cannot support customers, repairs, POS, inventory, purchasing, payments, invoices, staff roles, or LAN client operations. This is not a migration defect by itself; it is a clear implementation gap that must be addressed through a separately reviewed and approved schema proposal.

The existing architecture and workflow documents define useful domain invariants. The next step is to translate those concepts into a normalized logical model, resolve the open policy decisions below, then prepare an explicit migration proposal. No schema changes are authorized by this review.

## 2. Recommended application shell and navigation

Use a persistent desktop shell with:
- A compact collapsible primary navigation rail/sidebar; preserve the selected module and expand state.
- A top bar with global search, barcode/QR scan entry, current employee, connection/host status, language, notifications and quick actions.
- A context-aware page header with title, breadcrumb, primary action and optional filters.
- A main workspace that favors dense, keyboard-friendly tables and fast task completion over decorative dashboard cards.
- A persistent status area for database/host connection, pending sync-free LAN request state, active cash session and printer availability. Do not imply offline availability for a client disconnected from its host.
- Permission-aware navigation for usability, while every command is independently authorized by the backend.

Recommended module order:
1. Dashboard
2. Point of Sale
3. Repairs
4. Customers and Devices
5. Inventory
6. Purchasing and Suppliers
7. Invoices and Cash
8. Reports
9. Employees and Access
10. Settings, Backup and Diagnostics

The sidebar must not expose modules that the current role cannot use. The Super Admin's protected status is not a UI-only convention.

## 3. POS fast-checkout interaction

The POS workspace should be optimized for keyboard and scanner input:
- Focus the scan/search field on entry; scanner input behaves as keyboard-wedge text with configurable suffix handling.
- Resolve a barcode to one unambiguous product/serial unit. If multiple matches exist, present a disambiguation list; never guess.
- Add a scan to the cart only. Scanning must never itself post a sale, receive stock or adjust inventory.
- Cart rows show product, SKU, optional serial, quantity/unit, unit price, discount and line total. Preserve a clear price-override permission and reason flow.
- Support mixed cash/card/bank-transfer tenders, partial tender where policy permits, change calculation, customer association and receipt/invoice choice.
- Clearly distinguish draft, awaiting payment, posted, voided and refunded states.
- Require an explicit final confirmation to post. Prevent double submission in the UI and enforce idempotency in the service.
- Show stock availability as advisory until the backend atomically rechecks it during posting.
- Provide a fast return/refund workflow that links to the original sale and records inspection/disposition of returned stock.

Acceptance criteria: scanner throughput without mouse use; duplicate scan handling; ambiguous barcode; out-of-stock race; split tender; dropped-response retry; unauthorized discount; printer failure after successful posting; refund and cash drawer reconciliation.

## 4. Repairs workspace and technician workflow

Provide two complementary views:
- Queue board grouped by operational state, with saved filters for overdue, waiting approval, waiting parts, assigned to me and ready for pickup.
- Searchable table for ticket number, customer, device, model, received date, promised date, assigned technician, priority and state.

Repair detail should use a stable tab/section structure:
1. Intake and device condition
2. Diagnosis and quote revisions
3. Customer approvals
4. Work log and technician assignment
5. Parts reservation/consumption
6. Quality checklist
7. Payments, handover and history

Every transition must display its prerequisites and resulting effects before confirmation. Quote revision changes invalidate prior approval for the changed scope. Technician reassignment, status changes, parts use, delivery and reopen operations require distinct permissions and an audit trail. Keep customer device identifiers masked unless the employee has the specific permission.

## 5. Inventory, purchasing and supplier workspace

Inventory views should distinguish on-hand, reserved, available, quarantined/damaged and incoming quantities. Product detail should show identity, category, SKU/barcodes, unit/precision, serial tracking mode, compatibility, reorder point, cost visibility and movement history.

Purchasing should follow supplier -> purchase order -> goods receipt -> supplier return. Do not increase on-hand stock when an order is merely created. Receiving must support partial quantities, serial capture, discrepancy reason and atomic posting of receipt plus stock movements.

Stock counts should snapshot expected quantities at count start, record counted quantities and variance, and require approval according to configurable thresholds. Adjustment must create an immutable movement; it must not directly overwrite a balance. Transfers, if enabled within the single shop, must create linked out/in movements with explicit status and rollback policy.

## 6. Localization, Arabic RTL and printing

- Ship complete English, Arabic and French resource catalogs; no user-facing string should be hard-coded in a component.
- Arabic mode must set document direction to RTL and mirror layout semantics, not merely right-align text. Keep barcode, serial, SKU, phone number, invoice number and currency tokens directionally isolated to avoid bidirectional reordering.
- Use locale-aware dates/numbers while storing timestamps in UTC. Keep the configured business timezone explicit.
- Currency is DZD: Arabic display `د.ج`; English/French display `DA`. Persist currency code and integer minor units; do not store formatted strings as financial values.
- Define rounding policy and tax treatment before implementing totals. Do not assume a tax rate or claim legal compliance without current Algerian accounting/legal validation.
- Print templates should be separate from screen layouts and support A4 plus common receipt widths. Preview before printing, preserve an immutable issued-document snapshot, and distinguish reprint/copy from a newly issued document.
- QR codes must contain an opaque reference or secure URL-free payload, never customer personal data, device passcodes, database keys or session credentials.
- Test text shaping, Arabic/Latin mixed strings, long product names, page breaks, RTL tables, thermal printer margins, font fallback and PDF export.

## 7. Logical schema review — proposed entity inventory

The following is a candidate logical inventory, not final SQL. Use stable opaque primary keys for records shared through the LAN API; human-readable numbers remain separate display identifiers.

### Identity and authorization
- `users`: normalized unique username, display name, password verifier, active state, timestamps, protected-account marker.
- `roles`, `permissions`, `role_permissions`: stable role and permission keys; permission catalog is application-defined.
- `user_roles`: user/role relation plus grantor, grant time, revoker, revoke time and reason.
- `sessions`: token hash only, user, created/last-seen/expiry/revocation fields, client instance.
- `client_instances`: paired LAN client identity, public-key/certificate fingerprint, label, protocol version, pair/revoke timestamps.
- Super Admin uniqueness and protection must be enforced across every mutation route, including direct SQL paths where practical. Decide whether this is a protected user row plus invariant trigger or a dedicated singleton reference; test bootstrap interruption and recovery.

### Customers, devices and repairs
- `customers`, `customer_contacts`: minimal contact details, normalized search tokens, consent and retention metadata where required.
- `customer_devices`: optional customer link, make/model, serial/IMEI only when necessary, restricted fields and device metadata.
- `repair_tickets`: ticket number, customer/device references, intake snapshot, priority, promised date, assigned technician, current state, version and lifecycle timestamps.
- `repair_quote_revisions`, `repair_quote_lines`, `repair_approvals`: immutable quote revisions and approval bound to exact revision/hash.
- `repair_work_logs`, `repair_status_events`, `repair_quality_checks`, `repair_handover_events`, `repair_attachments`: append-oriented operational history and controlled attachment metadata.
- `repair_part_reservations` and `repair_part_consumptions`: link repair intent and actual stock movements without conflating reservation with consumption.

### Catalog, stock and procurement
- `product_categories`, `products`, `product_barcodes`, `product_compatibilities`, `product_serial_units`.
- `stock_locations`, `stock_movements`, optional `stock_balance_projections`, `stock_reservations`, `stock_count_sessions`, `stock_count_lines`.
- `suppliers`, `purchase_orders`, `purchase_order_lines`, `goods_receipts`, `goods_receipt_lines`, `supplier_returns`.
- A stock movement must reference its source document and preserve signed quantity, unit, actor, timestamp, reason and reversal relationship. Balance is a projection, never the sole source of truth.

### POS, finance and documents
- `sales`, `sale_lines`, `sale_events`, `payments`, `payment_allocations`, `refunds`, `refund_lines`.
- `cash_sessions`, `cash_movements`, `cash_counts`.
- `document_series`, `issued_documents`, `issued_document_lines`, `document_events`.
- Posted sales, payment allocations, stock movements, document numbering and audit event must commit atomically. Reversals are new linked records; posted records are not destructively edited.

### Platform, settings and governance
- `app_info` and SQLx migration metadata; do not maintain two competing schema-version authorities without a clear rule.
- `shop_settings`, `business_calendar_settings`, `idempotency_records`, `audit_events`, `backup_catalog`, `attachment_metadata`.
- Decide whether settings are typed singleton records or key/value entries with schema validation; avoid untyped arbitrary JSON for security-critical policy.
- Keep backup catalog metadata separate from backup payloads. Never store recovery passwords or encryption keys in ordinary tables.

## 8. Data types, constraints and index policy

- Use integer minor units for DZD money, with an explicit currency code and documented conversion/rounding rules. Do not use floating-point for money.
- Do not use SQLite REAL for stock quantity. Choose a product-level unit precision model; store scaled integers with an explicit scale or a validated decimal representation. Never mix units in one balance.
- Store UTC timestamps in a canonical format and use half-open intervals for reporting.
- Use foreign keys with deliberate ON DELETE policies. Restrict deletion for posted finance, stock, repair history, identity audit and issued documents; use archival/disable flags where appropriate.
- Add unique constraints for normalized usernames, barcode scope, ticket numbers, document-series sequence, serial/IMEI uniqueness where policy permits, and idempotency scope.
- Use CHECK constraints for nonnegative quantities where appropriate, valid enum/state keys, positive sequence values, and mutually consistent lifecycle fields. Do not encode every workflow transition as a CHECK; enforce transition graph in services and history.
- Index foreign keys and demonstrated queue/search paths: state + promised/created time, SKU/barcode, customer search key, source document, movement chronology, document number and audit chronology. Validate with realistic EXPLAIN QUERY PLAN and load tests.
- Avoid storing both mutable balance and ledger without a reconciliation mechanism and transactionally maintained projection.

## 9. Critical schema decisions still open

These are blockers to a final migration specification, not reasons to guess:
1. Exact inventory unit/precision model and whether fractional units are needed.
2. Negative-stock policy (recommended default: prohibit; define any exception explicitly).
3. Valuation method (candidate: weighted average for ordinary goods; serial-specific cost for high-value devices).
4. DZD line/document rounding, discount order, tax treatment and legal invoice fields.
5. Document series types, reset/effective-date policy and legal numbering requirements.
6. Customer/device data minimization, retention, masking and deletion/anonymization rules.
7. Exact repair state transition graph, cancellation/reopen policy and approval authority.
8. Cash session ownership, multi-terminal behavior, paid-in/out and closing variance rules.
9. LAN certificate provisioning, client identity rotation and host replacement recovery.
10. Audit integrity, retention, export and tamper-evidence strategy.
11. Attachment storage boundaries, size limits, malware handling and backup inclusion.
12. Database maintenance lock across multiple local processes and host service lifecycle.
13. Expected data volumes and concurrency benchmark thresholds.

## 10. Findings and required corrections before migration approval

| ID | Finding | Severity | Required treatment |
|---|---|---|---|
| DB-01 | Physical schema contains only `app_info`; no business tables exist. | Critical scope gap | Prepare and review complete initial business schema before claiming V1 business functionality. |
| DB-02 | Architecture uses conceptual entities but exact nullability, FK/delete rules and uniqueness are not yet specified. | High | Produce an entity/relationship matrix and constraint catalogue. |
| DB-03 | Money and quantity precision rules are not fully resolved. | High | Decide integer DZD minor units, quantity scale/unit, rounding and tax policies before DDL. |
| DB-04 | Repair quote approval is described, but approval binding to immutable quote revision needs a stable revision identity/hash. | High | Persist approval against exact revision; require renewed approval after material changes. |
| DB-05 | Idempotency is required but key scope, retention, request canonicalization and conflict response are not defined. | High | Define actor/client/operation scope, request hash, outcome retention and replay semantics. |
| DB-06 | Audit append-only intent is stated, but tamper evidence, sequence strategy and retention are open. | High | Define integrity verification and privileged export/retention controls. |
| DB-07 | LAN pairing/certificates and cross-process maintenance locking remain design-level only. | High | Complete threat model and Windows/Linux implementation design before LAN enablement. |
| DB-08 | Current startup runs bundled migrations automatically after opening the encrypted pool. | Medium/High | Keep migrations controlled and testable; before business migrations add backup/preflight/recovery gate. No migration is added by this review. |
| DB-09 | `app_info.schema_version` may duplicate SQLx migration history. | Medium | Establish one authoritative compatibility check and consistency validation. |
| DB-10 | The current process-local lifecycle gate is not a cross-process lock. | High | Add OS-level exclusive maintenance coordination before backup/restore or multi-process access. |

## 11. Migration-readiness gate

Do not write or run business migrations until all of the following are approved:
- Entity/relationship diagram and table catalogue.
- Column-level data dictionary (type, nullability, default, sensitivity classification).
- FK and delete policy matrix.
- Unique/check/index catalogue.
- Money, quantity, tax, numbering and timezone policies.
- Super Admin bootstrap and recovery invariants.
- Repair/POS/stock transaction boundaries and idempotency semantics.
- Audit and privacy model.
- Backup/restore and cross-process maintenance strategy.
- Fresh-install, upgrade, interruption, rollback-by-restore and corruption test plans.

When authorized later, implement the approved schema as immutable ordered migrations; never edit an applied migration. Test against disposable encrypted databases only. Do not use a real shop database for development or migration tests.

## 12. Current implementation truth

At the reviewed commit:
- SQLCipher-backed database initialization and one migration exist.
- The migration creates only `app_info` with schema version 1.
- The only registered Tauri command is read-only `get_database_health`.
- The business modules described above are specifications, not operational features.
- This review has not changed code, schema, migrations, database files, credentials or backups.
