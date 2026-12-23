# V1.0 Relational Schema and Index Design — Proposed, Not Implemented

**Status:** Logical/physical design proposal only. No DDL, migration, database file, or application code is changed by this document. It complements the column-level dictionary and data-policy register.

## 1. Design invariants

- One shop/location in V1.0; no branch partitioning.
- Standalone mode owns one local database. LAN mode has one authoritative database on the designated host; clients never open, mount, replicate, or migrate that database.
- SQLCipher encryption remains enabled. Encryption is not a substitute for authorization, integrity constraints, backups, or OS access controls.
- Store monetary values as integer minor units with an explicit currency code; never use binary floating point for persisted money. Store quantities as fixed-precision scaled integers with a declared scale per unit family; never use floating point.
- Persist timestamps as UTC instants; render in the configured shop timezone. Preserve original issued-document snapshots where later master-data edits must not rewrite history.
- Use immutable ledger/event rows for stock, payments, cash movements, audit, and issued documents. Correct mistakes with compensating records, not destructive edits.
- Every mutable business entity has a stable opaque identifier, created/updated timestamps, and an explicit lifecycle state where applicable.

## 2. Relationship catalogue

| Parent → child | Cardinality | Required integrity |
|---|---:|---|
| users ↔ roles via user_roles | many-to-many | unique (user_id, role_id); both FKs; prevent deletion/disablement of the sole Super Admin |
| roles ↔ permissions via role_permissions | many-to-many | unique pair; permissions seeded from a versioned static catalogue |
| customers → customer_contacts | 1-to-many | contact belongs to one customer; deletion policy must preserve historical references |
| customers → customer_devices | 1-to-many | device may have nullable customer only if explicitly detached; serial/IMEI access restricted |
| customer_devices → repair_tickets | 1-to-many | repair ticket references the received device snapshot |
| repair_tickets → quote revisions/lines/approvals | 1-to-many | revision numbers unique per ticket; approval references exact revision and actor |
| products → barcodes | 1-to-many | normalized barcode unique within the shop; multiple aliases allowed |
| products → serial units | 1-to-many | serial/IMEI unique where present; avoid exposing identifiers in logs |
| stock locations → stock movements | 1-to-many | every movement has source/destination semantics and a reason |
| products → stock movements/reservations | 1-to-many | movement ledger append-only; reservations bounded by available stock |
| suppliers → purchase orders → goods receipts | 1-to-many | receipt lines reference PO lines; received quantities cannot exceed approved remaining quantity without explicit exception |
| sales → sale lines/payments | 1-to-many | sale totals reconcile to lines, discounts, tax policy, and allocated payments |
| payments → payment allocations | 1-to-many | allocations cannot exceed captured/received amount; reversals are compensating entries |
| sales → refunds/refund lines | 1-to-many | refund quantity/value bounded by refundable original line balance |
| cash sessions → cash movements/counts | 1-to-many | movements belong to an open session or documented adjustment workflow |
| document series → issued documents | 1-to-many | unique (series_id, sequence); never reuse issued numbers |
| business records → audit events | 1-to-many polymorphic reference | actor, action, timestamp, correlation ID, before/after redacted digest |
| idempotency scope → idempotency records | 1-to-many | unique scoped key; bind request hash to stored result |

Polymorphic references must not be used where a normal FK can enforce integrity. Audit references are intentionally polymorphic and must be validated by service code; audit records remain even if the referenced business record is archived.

## 3. Required constraints

### Identity and authorization
- Unique normalized username under a documented Unicode/case-folding policy.
- Password hashes use the approved Argon2id profile; plaintext passwords are never persisted.
- Unique user-role and role-permission pairs.
- The Super Admin invariant must be enforced transactionally and protected against concurrent demotion, disablement, or deletion. A database trigger/constraint strategy is to be selected only after engine-specific concurrency tests.
- Role/permission changes and direct grants/revocations require an audit event in the same transaction.

### Repair workflow
- Ticket number unique within its numbering scope.
- State transitions validated against a finite transition graph, not arbitrary client-provided status strings.
- Quote revision number unique per ticket; accepted approval points to an immutable revision.
- A repair cannot be marked delivered unless the required approval/payment/exception conditions are satisfied by policy.
- Device identifiers are normalized and protected; uniqueness rules must account for shared, missing, replaced, or incorrectly supplied identifiers.

### Inventory and POS
- Stock quantities cannot become negative unless an explicitly approved back-order/negative-stock policy exists; default proposal is to reject negative available stock.
- Each stock movement has positive magnitude, valid movement type, source/destination rules, actor, timestamp, and source reference.
- Reservations cannot exceed available-to-promise quantity under serialized transaction logic.
- Sale line quantity and unit price are non-negative; discounts cannot exceed the configured permitted base.
- Refunds cannot exceed the remaining refundable amount.
- Payment allocation totals cannot exceed the associated payment amount or the remaining payable amount.
- Cash session close requires a counted amount or documented exception; expected and counted values remain separately stored.

## 4. Index plan

Create indexes only after query-plan and representative-volume testing. Candidate indexes:

| Table | Candidate index | Purpose |
|---|---|---|
| users | UNIQUE(normalized_username) | login lookup |
| sessions | (user_id, expires_at), (client_instance_id, revoked_at) | session validation/revocation |
| customers | normalized phone/email where policy permits | customer search |
| customer_devices | normalized IMEI/serial where unique | device lookup |
| repair_tickets | UNIQUE(ticket_number), (status, updated_at), (customer_id, created_at) | queue and history |
| quote revisions | UNIQUE(ticket_id, revision_no) | revision integrity |
| products | UNIQUE(sku), (active, category_id) | catalogue and POS |
| product_barcodes | UNIQUE(normalized_barcode), (product_id) | scan lookup |
| stock movements | (product_id, occurred_at), (location_id, occurred_at), (source_type, source_id) | ledger and traceability |
| reservations | (product_id, state, expires_at) | available stock |
| purchase orders | (supplier_id, status, created_at) | procurement |
| sales | UNIQUE(document_number), (status, issued_at), (customer_id, issued_at) | POS history |
| payments | (sale_id, captured_at), (method, captured_at) | reconciliation |
| cash movements | (cash_session_id, occurred_at) | cash drawer |
| audit events | (occurred_at), (actor_user_id, occurred_at), (entity_type, entity_id, occurred_at) | audit investigation |
| idempotency records | UNIQUE(scope, key), (expires_at) | safe retry |

Do not add redundant indexes that duplicate a UNIQUE constraint or the leftmost prefix of another index without measured benefit. Verify foreign-key child indexes for all high-write relationships.

## 5. Transaction boundaries

- A sale issue transaction atomically creates the sale snapshot, lines, stock movements/reservations settlement, payment records/allocations, document sequence consumption, audit event, and idempotency result.
- A repair transition transaction atomically validates the prior state, writes the transition, required quote/approval/payment effects, audit event, and idempotency result.
- A goods-receipt transaction atomically records receipt lines and stock movements, and updates PO received quantities.
- A refund transaction atomically validates refundable balances, writes refund records, payment reversal/credit effects, stock disposition where applicable, audit, and idempotency result.
- A failed transaction leaves none of the above effects committed. External printer, payment terminal, or notification effects use an outbox/retry design; they are not executed while holding a database write transaction.

## 6. Deletion, archival, and retention

Prefer restrictive FKs for financial, stock, repair, audit, and issued-document history. Use soft archival for master data only where business policy allows. Never cascade-delete ledger, payment, audit, or issued-document history. Customer erasure/anonymization rules require local legal review and must not corrupt mandatory accounting records. Define retention periods before implementation; do not invent statutory periods.

## 7. Query and performance acceptance

Test realistic data distributions, not empty-database demos. Include concurrent POS writes, repair queue filtering, barcode lookup, customer/device history, stock availability, reports, audit search, and backup reads. Capture query plans, p50/p95/p99 latency, write-lock duration, database growth, and index overhead. LAN capacity is determined by measured end-to-end results and documented hardware/network profiles, not a fixed client-count promise.

## 8. Decisions still blocking final DDL

Resolve money scale/currency extensibility, tax and rounding rules, quantity scales and unit conversion, serial-number uniqueness policy, customer retention/anonymization, stock valuation, document numbering reset policy, idempotency retention, audit anchor format, and Super Admin recovery. Reconcile each with the decision register and workflow documents.

## 9. Approval gate

This document is not a schema approval. Before DDL: close policy decisions, produce an exact engine-specific DDL catalogue, review constraints/triggers and lock behavior, test on disposable encrypted databases, demonstrate backup/restore and upgrade recovery, and obtain separate explicit approval for schema/migration implementation.
