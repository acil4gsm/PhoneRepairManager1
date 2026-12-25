# V1.0 Requirements Traceability Matrix

Status: living implementation audit. This matrix distinguishes code presence from acceptance evidence. A requirement is not VERIFIED merely because its source compiles or a documentation check passes.

## Scope baseline

- V1.0 target: Windows 10 and Windows 11, 64-bit.
- Linux is deferred to a later release; Linux packaging and acceptance tests are not V1.0 gates.
- Deployment modes: standalone offline, or LAN multi-computer with one authoritative Host backend/database and UI-only Clients.
- No database file on a network share, peer-to-peer replication, or client-side authoritative database.
- No live database, production encryption key, recovery secret, or signing key may be used in CI or test fixtures.
- Schema/migration changes require a separately approved schema package before implementation.

## Evidence states

- NOT_STARTED: no implementation code found for the requirement.
- IN_PROGRESS: relevant code exists, but required acceptance evidence or material parts remain incomplete.
- IMPLEMENTED_UNVERIFIED: implementation appears present, but the required automated verification has not yet passed on the audited commit.
- VERIFIED: all requirement-specific acceptance tests pass on the exact commit and supported platform, with retained evidence.
- BLOCKED: implementation cannot safely proceed until a named dependency or decision is resolved.
- DEFERRED: explicitly excluded from V1.0 by product scope.

A successful GitHub CI run proves only the checks that ran. A Windows x64 compile is not a Windows 10/11 install, upgrade, Smart App Control, backup/restore, or real-device end-to-end test.

## Current implementation assessment

| ID | Requirement | Current implementation evidence | Required remaining verification | State | Priority |
|---|---|---|---|---|---|
| DEP-01 | Standalone offline operation | Tauri desktop app with local SQLCipher database and local command services; no LAN listener found in runtime registration. | Network-disabled Windows 10/11 end-to-end workflow, startup, backup, restore, and update tests. | IN_PROGRESS | P0 |
| DEP-02 | LAN Host/Client with one authoritative database | Security and connection protocol is documented; no Host API, TLS listener, client transport, or enrollment runtime found in the audited source tree. | Implement Host/Client boundary, then pairing, TLS, revocation, compatibility, concurrency, restart, and soak tests. | NOT_STARTED | P0 |
| DEP-03 | Clients never access or replicate the database | Architecture explicitly forbids network-share SQLite and peer-to-peer replication; no LAN runtime exists yet. | Verify packaged Client contains no DB/key access path and test Host-only database ownership. | NOT_STARTED | P0 |
| LIC-01 | Seven-calendar-day trial and signed offline licensing | Licensing decisions are approved in product design; no runtime license module or license command registration found. | Implement trial anchor, signed offline keys, activation/transfer, rollback resistance, limited mode, UI, and adversarial tests. | NOT_STARTED | P0 |
| SEC-01 | Protected first-run Super Admin | Bootstrap and Super Admin invariants are implemented in authentication services and employee commands. | Expand direct-command tests for disable, archive, role reduction, concurrent bootstrap, and recovery. | IN_PROGRESS | P0 |
| SEC-02 | Argon2id password verifiers | Existing password hashing service is used for bootstrap, login, employee creation, and password reset. | Credential policy, reset, malformed input, and platform behavior tests. | IN_PROGRESS | P0 |
| SEC-03 | Deny-by-default backend authorization | Tauri commands call backend permission checks; dashboard independently checks permissions for each requested domain. | Automated permission matrix across every read/mutation command and role, including direct invocation bypass attempts. | IN_PROGRESS | P0 |
| SEC-04 | 30-minute idle sessions and failed-attempt audit | Session expiry/refresh and failed login-attempt logging are implemented; authentication tests exercise expiry and failed attempts. | Verify expiry under concurrent requests, revocation, clock changes, and Windows lifecycle. | IN_PROGRESS | P0 |
| SEC-05 | SQLCipher database and protected key lifecycle | Encrypted SQLite initialization, key-manager integration, and fail-closed startup paths exist. | Windows 10/11 missing-key, wrong-key, corruption, key-store loss, and upgrade recovery tests. | IN_PROGRESS | P0 |
| SEC-06 | Cross-process database ownership | A process-lock implementation exists; full Host lifecycle and process-crash behavior have not been accepted as complete. | Two-process contention, stale-lock recovery, forced termination, and Host/client ownership tests. | IN_PROGRESS | P0 |
| SEC-07 | Auditable sensitive actions and tamper evidence | Audit records are written for multiple authentication, employee, finance, and repair mutations. A complete coverage audit and detached integrity-anchor verification are not established. | Mutation-to-audit coverage matrix, tamper detection, independent anchor verification, and retention tests. | IN_PROGRESS | P0 |
| CUS-01 | Customer/device privacy-scoped records | Customer and device CRUD/read services and permission checks exist. | Verify privacy scope, archival behavior, cross-customer access, retention/export policy, and direct command authorization. | IN_PROGRESS | P1 |
| REP-01 | Versioned repair lifecycle | Repair orders, version checks, status transitions, and repair detail editing exist. | Complete transition matrix, stale-write, approval/quote, cancellation, delivery, and end-to-end tests. | IN_PROGRESS | P0 |
| REP-02 | Repair parts linked to stock ledger | Repair part consumption is exposed in the repair UI and backend; it requires repair/inventory permissions, an in-repair status, available stock, an idempotency UUID, and an immutable movement record. Rust tests cover atomic/idempotent consumption and rejection cases. | Full UI-to-database workflow, concurrent last-unit consumption, stock reconciliation, and Windows E2E. | IN_PROGRESS | P0 |
| INV-01 | Immutable stock movement ledger | Inventory movement ledger, guards, and transactional stock updates exist; tests cover negative-stock prevention and rollback. | Full reconciliation across opening balances, receipts, returns, sales, adjustments, and repair use. | IN_PROGRESS | P0 |
| INV-02 | Device serial/IMEI identity and uniqueness | Device catalog exists; complete normalization and duplicate policy acceptance is not yet evidenced. | Confirm IMEI/serial normalization, uniqueness scope, privacy, and duplicate tests. | IN_PROGRESS | P0 |
| PUR-01 | Purchase orders and partial receipts | Supplier, purchase order, receipt, and supplier return services exist; posted receipts update stock transactionally and create balanced inventory/GRNI journal accruals. Supplier returns reverse available supplier-specific unbilled GRNI and inventory; duplicate posting is rejected. | Full lifecycle, concurrent receipt, cancellation, return, and inventory/ledger reconciliation tests on Windows E2E. | IN_PROGRESS | P0 |
| PUR-02 | Supplier invoice matching | Linked supplier bills can be capped by aggregate posted receipt value for the associated purchase order. For linked bills, journal posting clears GRNI rather than debiting inventory again. Integration tests cover receipt accrual, supplier return reduction, supplier bill clearing, over-return rejection, and duplicate return-post rejection. | Implement line-level PO/receipt/invoice matching and supplier credit-note linkage for returns after invoice recognition; test partial/duplicate/over-billing cases. No line-level three-way match is claimed. | IN_PROGRESS | P0 |
| POS-01 | Atomic checkout and immutable sale snapshots | POS posting, invoice snapshots, stock movements, and idempotency checks exist. | Full checkout, concurrent last-unit, pricing changes, retry mismatch, rollback, and crash-recovery tests. | IN_PROGRESS | P0 |
| POS-02 | Split tender and reversal-based refunds | Payment allocation, customer credit, credit notes, and refund services exist. | Full partial/split payment, allocation invariants, partial refund, over-refund, and reversal reconciliation suite. | IN_PROGRESS | P0 |
| FIN-01 | Cash sessions and reconciliation | Cash register open/close, cash transactions, bank reconciliation, and financial reporting services exist. | Concurrent close, variance, source linkage, journal reconciliation, and end-of-day tests. | IN_PROGRESS | P0 |
| FIN-02 | DZD precision, rounding, and tax policy | Monetary values use integer minor units and FX snapshots; full tax and rounding policy acceptance is not evidenced. | Approve and test DZD rounding, discount allocation, tax behavior, FX conversions, and invoice totals. | BLOCKED | P0 |
| DOC-01 | Transactional, non-reused document numbers | Unique document identifiers and transactional posting paths exist. | Concurrent allocation, rollback/non-reuse policy, numbering reset, and backup-restore tests. | IN_PROGRESS | P0 |
| BAK-01 | Verified encrypted backups | Manual/automatic backup, archive validation, retention, and recovery-key workflows exist. | Windows scheduling, disk-full, external-drive loss, power interruption, corruption, and retention drills. | IN_PROGRESS | P0 |
| BAK-02 | Safe restore with current encryption protection | Restore staging and validation commands exist. | Complete destructive-free restore drills on disposable Windows environments, including lost key and interrupted activation. | IN_PROGRESS | P0 |
| UX-01 | Operational UI backed by real services | Customer/device, repairs, inventory, purchasing, finance, employee management, and dashboard data paths exist. The dashboard reads database aggregates; unused demo data remains in the source tree. | Complete role-specific user journeys and remove or quarantine obsolete demo fixtures after reference audit. | IN_PROGRESS | P1 |
| UX-02 | English, Arabic RTL, and French | Translation dictionaries and Arabic RTL layouts exist across core screens. | Automated translation-key parity, overflow, bidi, print, keyboard, and screenshot tests on Windows. | IN_PROGRESS | P1 |
| UX-03 | Barcode/QR workflows | No complete barcode/QR label, scan-to-search, or document tracking workflow was confirmed in this audit. | Implement and test supported scanners, payload validation, labels, and repair/inventory lookup. | NOT_STARTED | P1 |
| PLT-01 | Supported V1.0 desktop platform | Windows x64 desktop compile workflow exists and has passed on prior audited commits. Linux is deferred from V1.0. | Clean install/upgrade/uninstall on Windows 10 and 11, architecture checks, and offline install tests. | IN_PROGRESS | P0 |
| PLT-02 | Signed release and Smart App Control compatibility | Signing and reputation validation are not complete; no production signing key may be stored in the repository. | Secure signing pipeline, timestamping, installer signature verification, reputation/SAC testing, and provenance. | NOT_STARTED | P0 |
| OPS-01 | LAN capacity based on benchmarks | LAN runtime and performance harness are not implemented. | After Host/Client implementation, benchmark increasing concurrent clients and run soak/partition tests. | NOT_STARTED | P1 |
| OPS-02 | Recovery and secret-safe diagnostics | Startup status, database health, backup validation, and typed error paths exist. | Fault injection, secret/path redaction audit, support bundle review, and recovery runbooks. | IN_PROGRESS | P1 |

## Current CI evidence

The audited branch is `feature/mvp-windows-foundation`. CI evidence is tied to the exact commit SHA; historical runs are not substituted for later commits.

- Commit `2683803cd9bebab9a88b1088a506d482fe880055`: Rust CI push run `51792792391` and PR run `51792796858` passed formatting, Rust tests, and Clippy. Windows x64 desktop build push run `51792792291` and PR run `51792796923` passed. Frontend CI PR run `51792796854` passed unit tests, ESLint, and production build.
- This commit adds a negative-path integration assertion to the encrypted backup round-trip test: a corrupted archive passed to `stage_restore` must fail without leaving a staged database, restore marker, or rollback file. The assertion runs before any OS credential-store write is reached, so it does not require a CI keyring fixture.
- The immediately preceding restore-lock correction commit `b4a243eb82ecd85cc966828ab78ee14413a57c59` also passed Rust CI, Windows x64 desktop build, and Frontend CI (push and PR runs).
- CI compile/test success is not equivalent to Windows 10/11 installation, upgrade/uninstall, signing, Smart App Control, LAN, or full restore acceptance. Successful failure-path staging coverage does not replace a successful end-to-end restore activation drill.
- Current audited PR head `5766c3c865dd9ce974c6482f4845d42815d8c77a` passed all applicable workflows: push Rust CI run `51809899553`, push Windows Desktop Build run `51809899559`, PR Rust CI run `51809906161`, PR Windows Desktop Build run `51809906058`, and PR Frontend CI run `51809906222`. All five runs completed with conclusion `success`.
- The current PR head includes the GRNI test bind correction from `b1126a65e8f1c5c57e2a60d5819b7a45c13ef765` and adds an integration assertion that a supplier return cannot be posted twice. The test source was inspected at the exact PR head.
- This evidence confirms CI on the PR head only. It does not establish line-level three-way matching, supplier credit-note support, production licensing, LAN Host/Client, successful full restore activation, Windows 10/11 installation, code-signing, or Smart App Control acceptance.

## Change control

- Stored-data and schema/migration changes require a separately approved schema package before implementation.
- Never test against the user's real database, encryption key, backup, recovery code, or signing key.
- Do not merge PR #11 into `main` without separate explicit approval.
- Keep evidence and test reports, including failures and corrective reruns.


### Supplier credit-note schema foundation (2026-12-25)
- Migration `20261225000100_supplier_credit_notes.sql` adds additive nullable provenance fields for supplier bill/return lines, supplier credit-note headers/lines, supplier/item checks, and a cumulative posted-credit quantity ceiling; schema version advances to 14.
- Existing aggregate bill/return lines remain unmatched (NULL provenance); no historical relationships are fabricated.
- This is schema foundation only. No runtime command, journal posting, AP/payment allocation treatment, UI, or end-to-end acceptance is claimed. CI for the migration commit is pending.


### Supplier credit-note schema status (2026-12-25)
- Schema version 16 now includes nullable source-line provenance and supplier credit-note header/line tables.
- Posting-time database guards revalidate supplier/bill identity, currency and FX snapshot, source receipt, cumulative credited quantity, and monetary/base amounts. Draft notes are rechecked at posting so multiple drafts cannot independently exceed the same source bill-line balance.
- Runtime create/list/post commands, balanced Dr AP / Cr Inventory journal entries, supplier payment/credit balance treatment, return stock movement, UI, and integration tests are not implemented. Treat this as a database foundation only.
- No CI runs were returned for the current migration head; SQL migration execution and all CI acceptance remain pending.

- Schema version 16 adds exact source-bill-line ownership checks on credit-note line insertion and posting. A same-supplier line from a different bill is explicitly rejected. A disposable-SQLite regression test now covers this cross-bill case; it is not yet CI-verified. A second regression scenario verifies that cumulative quantity/amount limits are rechecked when a second draft is posted after an earlier credit note has posted; CI is pending.
