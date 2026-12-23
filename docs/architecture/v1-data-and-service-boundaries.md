# V1.0 Data Model and Service-Boundary Design

**Status:** Design proposal only — not an approved database migration.
**Baseline reviewed:** `main` at `c6d517544ae45e4d9d8d6641c3e6294870ff2ad4`.
**Scope:** Offline standalone operation and the approved LAN host/client topology.

This document defines domain boundaries and invariants. It intentionally contains no executable SQL, migration, schema mutation, or claim that these features are implemented.

## 1. Deployment topologies

### Standalone
- One desktop process on one computer owns the local SQLCipher database.
- All business services execute locally; normal operation has no internet or LAN dependency.
- UI calls typed application commands; UI components never issue SQL or access database files.

### LAN multi-computer
- One designated host owns the backend process and the only authoritative database.
- Client computers communicate with the host through a versioned application API over the shop LAN.
- The SQLite database and its WAL/SHM files remain on the host's local filesystem. Never place the live database on SMB/NFS/network shares.
- Clients do not open SQLite, receive database credentials, or maintain independently writable copies. Peer-to-peer replication is out of scope.
- The host must be explicitly configured to accept LAN clients. Standalone remains the default and must not silently expose a network listener.

### Shared application boundary
Use domain application services behind an interface that can be invoked locally in standalone mode or through the host API in LAN mode. Keep transport DTOs separate from persistence models. The frontend should not know whether a command is local or remote.

## 2. Proposed bounded contexts

1. **Identity and access:** employees, credential verifiers, roles, permissions, user-role assignments, sessions, recovery and first-run Super Admin bootstrap.
2. **Customers and devices:** customer contact records, customer-owned devices, device identifiers and privacy-conscious search.
3. **Repairs:** repair tickets, intake condition, diagnosis, quoted work, assigned technician, status transitions, parts consumption, labor, attachments metadata and repair history.
4. **Catalog and inventory:** product categories, products/SKUs, optional device compatibility, locations/bins, stock balances as projections, immutable stock movements, serial/IMEI tracking where applicable, barcode/QR identifiers.
5. **Purchasing:** suppliers, purchase documents, purchase lines, receiving and supplier returns.
6. **Sales and POS:** sales, line items, discounts, taxes if configured, payments, refunds/voids, cash sessions and receipts.
7. **Invoices and numbering:** issued document snapshots, configurable series, immutable issued numbers, print/render metadata.
8. **Finance and reporting:** cash movements, payment allocation, daily summaries and reports derived from committed source transactions.
9. **Audit and operations:** append-only audit events, application settings, idempotency records, backup catalog and schema metadata.

Do not collapse stock movement, payment, repair status history or audit history into mutable text fields on parent records.

## 3. Core entity groups (logical proposal)

Names below are conceptual, not final SQL identifiers.

### Identity
- User: stable ID, normalized unique username, display name, password hash, active flag, timestamps.
- Role and Permission: stable identifiers and static permission keys.
- UserRole: many-to-many assignment with grant/revoke actor and timestamps.
- Session: random opaque token represented in storage only by a cryptographic hash, expiry, revocation and last-activity metadata.
- Super Admin invariant: exactly one protected bootstrap identity; cannot be deleted, disabled, demoted or detached from required administrative access through ordinary UI/API operations. Enforce in service rules and database constraints/triggers where feasible; test every mutation path.

### Customer, device and repair
- Customer and CustomerContact.
- CustomerDevice: optional customer link, manufacturer/model, serial/IMEI stored with restricted access, descriptive attributes.
- RepairTicket: human-readable ticket number, customer/device references, intake and promised dates, status, priority, assigned user, quote and lifecycle timestamps.
- RepairLine/WorkItem: labor/service details and quantities.
- RepairPartUsage: links repair work to inventory movements; posting consumption must be atomic with the relevant repair transition.
- RepairStatusHistory: append-only from/to status, actor, timestamp and reason.
- RepairAttachment: metadata and controlled file storage reference; never trust arbitrary filesystem paths supplied by clients.

### Inventory and purchasing
- Product, Category, SKU/barcode, optional Compatibility.
- StockLocation and StockMovement.
- StockMovement is the authoritative quantity history: receipt, sale, repair consumption, customer return, supplier return, adjustment and transfer. Store actor, source document, reason, timestamp and signed quantity in a consistent unit.
- A cached stock balance may be maintained for speed, but it must be reconcilable from movements. Negative stock policy must be explicit and enforced atomically.
- Purchase, PurchaseLine, GoodsReceipt and SupplierReturn. Receiving must create stock movements in the same transaction as receipt posting.

### Sales, invoices and payments
- Sale and SaleLine capture a snapshot of product description, SKU, unit price, discount and applicable tax at sale time. Later catalog edits must not rewrite historical receipts.
- Payment and PaymentAllocation represent method, amount, reference and allocation to documents. Refunds are separate reversing records, not destructive edits.
- CashSession and CashMovement capture opening float, cash in/out, expected closing amount and counted closing amount.
- IssuedInvoice/Receipt stores immutable document identity and the exact legal/business snapshot needed to reproduce the issued document. Voiding is a recorded event with actor/reason; never recycle issued numbers.
- All financial values use integer minor currency units (DZD centimes) with explicit currency code. Avoid binary floating-point for money. Define rounding and tax rules before implementation.
- A sale posting transaction must atomically create the sale, lines, stock movements, payment allocations, invoice numbering record and audit event. If any part fails, none of the posting should commit.

## 4. Integrity and concurrency invariants

- Use stable non-recycled IDs (UUID/ULID family selected during implementation) for entities crossing the LAN API. Human-readable ticket/document numbers are separate.
- Enable and test foreign keys on every SQLite connection; define explicit delete behavior. Prefer restrictive deletion for posted financial, stock, repair and audit records.
- Use UTC timestamps in storage; convert to local time for display. Preserve business timezone/configuration for day/week reporting.
- Use integer money and explicit quantity precision/unit rules. Do not assume every inventory item has an integer quantity; define per-product unit precision.
- Every multi-record business posting is one database transaction. Validate permissions and business preconditions inside the same service operation; re-check stock and sequence allocation in the transaction.
- Use optimistic concurrency/version fields for editable records where stale client screens could overwrite newer data. Return a conflict response with current version, not silent last-write-wins.
- Add idempotency keys to client-originated posting commands (sales, payments, repair transitions, receiving, refunds). Persist key, actor/device scope, request hash and outcome. A retry after a dropped LAN response must return the original outcome and must not double-post.
- Serialize critical number allocation and stock checks through transactions. SQLite is single-writer; keep write transactions short and never await network I/O while a transaction is open.
- Add indexes only for demonstrated access paths: normalized usernames, barcode/SKU, ticket/document numbers, customer search keys, foreign keys, status/date queues, movement source and audit chronology. Verify query plans against realistic data.
- Avoid hard deletes for records with financial or audit significance. Use explicit cancellation/archival state and append-only reversal events.

## 5. LAN trust and API requirements

- Host API is versioned and exposes business operations, never arbitrary SQL or generic table CRUD.
- Pairing is explicit: host-generated pairing secret/code, short expiry, one-time use, administrator approval, client identity and revocation. Do not use a shared hard-coded password.
- Authenticate every request; authorize each operation server-side using current role assignments. Client-side permission hiding is usability only, not security.
- Protect transport with authenticated encryption. Define certificate provisioning, host identity verification, rotation and recovery before implementation; do not silently fall back to plaintext when secure transport setup fails.
- Bind only to intended LAN interfaces after opt-in; document firewall requirements; rate-limit authentication and pairing attempts; log security-relevant events without logging passwords, session tokens, keys or sensitive device identifiers.
- Set request size/time limits, strict DTO validation, protocol compatibility negotiation and safe error responses. Never expose SQL, filesystem paths, stack traces or cryptographic material.
- Track connected client instances and app/API compatibility. Host remains authoritative if clients disconnect; queued retries must use idempotency keys.
- Plan graceful host shutdown: stop accepting new work, drain in-flight operations, persist state and notify clients where possible.

## 6. Database lifecycle, backup and restore

The current lifecycle gate coordinates operations only inside one process. It is not a cross-process lock and does not protect a LAN service or another local process by itself.

Before backup/restore is exposed:
- Define a host-wide maintenance coordinator and OS-level exclusive lock with documented behavior on Windows and Linux.
- Ensure only the host backend can access the live database in LAN mode.
- Use SQLite-supported consistent snapshot/backup behavior; do not copy only the main DB file while WAL activity may exist.
- Follow the approved `.prmbak` design: write to a partial file, verify archive structure, cryptographic integrity and record counts, then atomically publish without overwrite.
- Restore must be an explicit maintenance operation: stop business traffic, verify backup and recovery credentials, restore to a temporary location, validate schema/integrity/encryption, preserve rollback path, then atomically switch. Never overwrite the only recoverable copy.
- Reconcile key-store availability and recovery-key policy. Missing key must fail closed; never silently create a replacement key for an existing encrypted database.
- Backups contain sensitive shop/customer data and must be excluded from logs, telemetry and repository artifacts.

## 7. Schema evolution and migration governance

- Keep migrations immutable once released. Never edit an applied migration; add a forward migration.
- Each migration has a unique ordered identifier, checksum and declared minimum/maximum compatible app version.
- On startup, verify database identity, encryption access, migration history and schema version before enabling business commands.
- Back up and verify before any destructive or data-transforming migration. Define preflight, transactional behavior, postflight invariants and recovery procedure per migration.
- Test upgrade from every supported released schema fixture, fresh install, interrupted migration, corrupted migration history, missing key, wrong key and disk-full behavior.
- A downgrade must not be improvised by running reverse SQL. Use a tested backup restore or an explicit forward repair migration.
- Migration execution is a release-controlled operation, not a side effect of unrelated application code.

## 8. Audit, privacy and observability

- Append audit events for authentication outcomes, user/role changes, price/discount overrides, stock adjustments, repair status changes, document issue/void, payment/refund, backup/restore and security configuration.
- Record actor, action, target type/ID, timestamp, correlation ID, outcome and a minimal structured before/after diff where appropriate.
- Never record passwords, password hashes, session secrets, database keys, recovery passwords, full payment credentials or unnecessary IMEI/serial values.
- Restrict audit viewing/export to explicit permissions. Detect and report audit sequence gaps or integrity failures.
- Reports must derive from posted source records and clearly distinguish draft, posted, voided and refunded amounts.

## 9. Test strategy required before production use

- Unit tests: permission matrix, state machines, money rounding, quantity rules, numbering, idempotency and validation.
- Database integration tests: foreign keys, unique constraints, transaction rollback, concurrent stock deduction, sequence allocation, immutable snapshots and migration compatibility.
- Security tests: Super Admin invariants, privilege escalation, session expiry/revocation, password verification, pairing replay, revoked clients, malformed DTOs, rate limits and secret redaction.
- LAN tests: host/client disconnects, duplicate retry after lost response, concurrent clients, incompatible protocol versions, host shutdown/restart and network interruption during long operations.
- Backup tests: active-write snapshot, partial/corrupt archive, wrong recovery password, interrupted restore, rollback, retention, unavailable external destination and cross-process exclusion.
- Performance tests: representative shop datasets and concurrent client workloads. Capacity is determined by measured latency, integrity and resource use, not an arbitrary device-count ceiling.
- Release tests: Windows 10/11 and explicitly selected Linux distributions; clean install/upgrade/uninstall; code signing and Smart App Control reputation validation on Windows.

## 10. Explicitly unresolved before schema approval

The following must be finalized as a coherent migration proposal, not guessed during coding:
1. Exact entity/table names, columns, types, constraints and delete policies.
2. Product unit/precision model and stock-negative policy.
3. DZD rounding, tax/discount and invoice-numbering rules.
4. Customer/device data minimization, retention and access permissions.
5. Repair state machine and which transitions post stock/financial effects.
6. Cash-session and payment-allocation rules.
7. LAN pairing, certificate bootstrap/rotation and client revocation details.
8. Audit integrity/retention and attachment storage boundaries.
9. Backup format versioning, migration interaction and recovery workflow.
10. Performance dataset and acceptance thresholds.

**Approval boundary:** This document is a design baseline only. It does not authorize creating tables, editing migration files, running schema changes, or touching any user's real database.
