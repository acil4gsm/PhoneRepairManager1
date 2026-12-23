# V1.0 Requirements Traceability Matrix

Status: planning baseline. IDs provide stable references for design, implementation, and test evidence; they do not assert implementation completeness.

| ID | Requirement | Design source | Implementation boundary | Required verification | Priority |
|---|---|---|---|---|---|
| DEP-01 | Offline standalone mode | Architecture baseline | App bootstrap/local services | Network-disabled E2E | P0 |
| DEP-02 | LAN host/client, one authoritative DB | Architecture/contracts | Host API/client transport | Multi-client and host-restart tests | P0 |
| DEP-03 | No client-side DB replication | Architecture baseline | Deployment boundary | Package/network inspection | P0 |
| SEC-01 | Protected first-run Super Admin | Identity/permission design | Identity service | Bootstrap/invariant tests | P0 |
| SEC-02 | Argon2id password verifiers | Identity design | Credential service | Credential lifecycle tests | P0 |
| SEC-03 | Deny-by-default backend authorization | Permission matrix | Command middleware/services | Direct command/API tests | P0 |
| SEC-04 | 30-minute idle expiry; failed attempts logged, no auto-lockout | Identity design | Session/auth services | Session/auth audit tests | P0 |
| SEC-05 | Encrypted SQLite and protected key lifecycle | Architecture/security | Key manager/database | Missing/wrong-key/integrity tests | P0 |
| SEC-06 | Cross-process DB ownership | Consistency review | Runtime lock | Two-process/crash tests | P0 |
| SEC-07 | Auditable sensitive actions and tamper evidence | Audit design | Audit service | Coverage and anchor verification | P0 |
| CUS-01 | Privacy-scoped customer/device records | Repair workflow/entities | Customer/device services | Access/export tests | P1 |
| REP-01 | Versioned repair lifecycle and quote approval | Repair workflow | Repair service | Transition/stale/retry tests | P0 |
| REP-02 | Parts use linked to stock ledger | Repair/inventory | Repair/inventory transaction | Concurrency/rollback tests | P0 |
| INV-01 | Immutable stock movement ledger | Inventory workflow | Inventory service | Ledger reconciliation | P0 |
| INV-02 | Serial/IMEI identity and uniqueness | Dictionary/consistency review | Catalog/serial service | Normalization/duplicate tests | P0 |
| POS-01 | Atomic checkout and immutable sale snapshots | POS/contracts | POS service | Crash/retry/last-unit tests | P0 |
| POS-02 | Split tender and reversal-based refunds | POS workflow | Payment/refund services | Allocation/refund tests | P0 |
| FIN-01 | Cash sessions and reconciliation | Cash workflow | Cash service | Concurrent close/variance tests | P0 |
| DOC-01 | Transactional, non-reused document numbers | Invoice workflow | Document service | Concurrent allocation tests | P0 |
| FIN-02 | Defined DZD precision, rounding, tax policy | Policy register | Money/tax domain | Golden values/local review | P0 |
| BAK-01 | Verified encrypted backups | Backup design | Backup service | Consistency/integrity/retention | P0 |
| BAK-02 | Safe restore with current encryption protection | Backup design | Recovery service | Interrupted restore/drill | P0 |
| UX-01 | Real workflows replace placeholders/demo data | UX review | React modules/service facade | E2E journeys | P1 |
| UX-02 | English, Arabic RTL, French | UX review | Localization/layout/print | Translation/bidi/screenshot tests | P1 |
| UX-03 | Barcode/QR workflows | UX review | Scanner/document/catalog adapters | Device and payload tests | P1 |
| PLT-01 | Windows 10/11 and supported Linux | Release gates | CI/packaging | Clean install/upgrade/uninstall | P0 |
| PLT-02 | Signed release and SAC/reputation validation | Release gates | Release engineering | Signature/reputation validation | P0 |
| OPS-01 | LAN capacity based on benchmarks | Concurrency plan | Performance/operations | Load and soak reports | P1 |
| OPS-02 | Recovery and secret-safe diagnostics | Contracts/release gates | Operations | Fault injection/runbook drill | P1 |

## Evidence states
- NOT_STARTED: no implementation evidence.
- IN_PROGRESS: code exists; acceptance evidence incomplete.
- IMPLEMENTED_UNVERIFIED: code merged; required tests not passed.
- VERIFIED: required tests pass on exact commit and platform.
- BLOCKED: unresolved owner decision or external dependency.
- DEFERRED: excluded from V1.0 with owner approval.

A documentation CI pass does not move a runtime requirement to VERIFIED.

## Current baseline assessment
The reviewed application remains a prototype shell with encrypted database initialization and a read-only health command. Most business capabilities are design-only or NOT_STARTED. The current migration contains only app metadata. This matrix is not evidence that business workflows or LAN mode are implemented.

## Change control
Requirement changes record rationale, owner, affected design documents, schema/security impact, and tests. Stored-data or migration changes require separate approval before implementation.
