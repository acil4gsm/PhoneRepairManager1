# MVP implementation track

Status: active implementation and audit on `feature/mvp-windows-foundation`. This document records current code scope and remaining acceptance gates; it is not a production release declaration. Check GitHub Actions for exact-commit results before treating a check as passed.

## Target

Deliver a genuinely usable Windows 10/11 x64 standalone MVP for a small or medium phone-repair shop. The MVP must use the existing Tauri + React + Rust + SQLCipher architecture and must not be a demo-data-only interface.

## Implemented application areas

1. First-run Super Admin bootstrap, Argon2id credentials, opaque sessions, SHA-256 token-hash persistence, 30-minute idle expiry, logout, failed-login audit records, and backend permission checks.
2. Employee listing/creation, activation/deactivation, password reset, and role assignment with Super Admin protections.
3. Customer and device records linked through the repair workflow.
4. Repair orders with versioned updates, status transitions, diagnosis/notes, and searchable job numbers.
5. Inventory catalog and immutable stock movement ledger, including repair part consumption with idempotency and stock guards.
6. Supplier records, purchase orders, partial/full receipts, supplier returns, and immutable posted documents.
7. Supplier bills and payments; optional PO linkage is currently an aggregate posted-receipt-value cap, not a complete line-level three-way match.
8. POS sales, immutable invoice snapshots, DZD/EUR/USD historical FX support, payment allocations, customer advances, credit notes, and refunds.
9. Cash register sessions, expenses, cash over/short accounting, daily closing snapshots, bank reconciliation, and date-range finance reports.
10. Dashboard figures read from persisted records and permission-checked independently by domain.
11. Manual and scheduled encrypted backups, recovery-code setup, validation, retention, internal/external destination handling, missed-run catch-up, and staged restore.
12. Arabic, English, and French UI, including RTL for Arabic.
13. Isolated migration/workflow tests, frontend CI, Rust CI, and Windows x64 desktop compilation.

Implementation presence does not mean all end-to-end acceptance gates have passed.

## Implementation constraints

- All authorization decisions are enforced in Rust; frontend visibility is not a security boundary.
- Passwords and raw session tokens are never persisted or logged.
- Money is represented as integer minor units per currency, with DZD as the accounting base currency; foreign-currency transactions retain their applied historical FX rate. No floating-point monetary storage.
- Purchase receipt posting and supplier return posting atomically update stock movements, on-hand balances, source documents and audit events. Posted source documents cannot be rewritten; duplicate source movements are rejected.
- Every business write is transactional and validated server-side.
- The current encrypted user database, its keyring entry, backups and customer data must not be opened, migrated, replaced or otherwise touched during implementation or CI.
- Migration tests use disposable in-memory or temporary databases only.
- Any schema change requires a separately approved schema package, a new additive migration, and isolated migration tests.
- No live user database, database key, backup, recovery code, or signing key may be accessed during implementation or CI.
- No changes are merged into `main` without explicit approval.
- Windows Defender and Smart App Control remain enabled; no security-control bypasses.
- V1.0 supports Windows 10/11 x64 only. Linux is deferred to a later release.
- LAN Host/Client and runtime licensing remain unimplemented; their designs are documented and approved, but they are not production features yet.
- Full line-level supplier invoice matching, barcode/QR workflows, statutory tax/e-invoicing policy, full statutory accounting, automated bank-statement import, production code signing, and Windows restore drills remain outstanding.

## Remaining delivery and acceptance gates

- Gate A: complete backend permission-matrix and Super Admin invariant tests.
- Gate B: end-to-end customer, device, repair, repair-part consumption, inventory, and purchasing workflows.
- Gate C: line-level supplier invoice matching, including returns and credits, with ledger reconciliation.
- Gate D: finance lifecycle, money/rounding policy, document numbering, and reporting reconciliation.
- Gate E: backup scheduling, corruption/power-loss/disk-full fault injection, and complete restore drills on disposable Windows 10/11 systems.
- Gate F: approved trial/licensing implementation and offline activation/rollback tests.
- Gate G: LAN Host/Client implementation, secure pairing/TLS, revocation, multi-client concurrency, host restart, and load/soak tests.
- Gate H: barcode/QR, printing, localization, accessibility, and complete role-specific UI journeys.
- Gate I: clean Windows 10/11 x64 install/upgrade/uninstall, offline behavior, Smart App Control, signing, and release provenance.
- Gate J: all required Frontend CI, Rust CI, and Windows x64 build workflows pass on the exact release-candidate commit.

A gate is complete only when its exact-commit evidence is retained. A branch, source file, unit test, or successful desktop compile alone is not proof of a production-ready MVP.
