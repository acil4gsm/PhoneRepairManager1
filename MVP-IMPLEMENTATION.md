# MVP implementation track

Status: Stage 6 POS and finance workflows implemented and CI-verified on commit `a88593411c2f6be29cf460f0bf4121b159d3a6aa`; implementation branch `feature/mvp-windows-foundation` remains open and unmerged.

## Target

Deliver a genuinely usable Windows 10/11 x64 standalone MVP for a small or medium phone-repair shop. The MVP must use the existing Tauri + React + Rust + SQLCipher architecture and must not be a demo-data-only interface.

## Included in the MVP

1. First-run Super Admin bootstrap and secure sign-in.
2. Argon2id password hashing, opaque random sessions, SHA-256 token-hash persistence, 30-minute idle expiry, logout and server-side permission checks.
3. Customer records.
4. Device records linked to customers.
5. Repair orders with status transitions and searchable job numbers.
6. Inventory catalog, immutable stock ledger, opening balances, purchases, returns and adjustments.
7. Supplier records, editable purchase-order drafts, order placement, partial/full goods receipts, supplier returns and immutable posted documents.
8. Dashboard figures derived from persisted records.
9. Arabic, English and French UI, including RTL for Arabic.
10. Isolated migration and workflow tests and a Windows x64 build.
11. POS sales and immutable invoices, DZD/EUR/USD historical-rate support, partial payments, customer advances, credit notes and refunds.
12. Cash register sessions, expenses, supplier bills/payments, cash over/short accounting, date-range finance reports and daily closing snapshots.
13. Bank transactions and immutable manual statement reconciliation.

## Implementation constraints

- All authorization decisions are enforced in Rust; frontend visibility is not a security boundary.
- Passwords and raw session tokens are never persisted or logged.
- Money is represented as integer minor units per currency, with DZD as the accounting base currency; foreign-currency transactions retain their applied historical FX rate. No floating-point monetary storage.
- Purchase receipt posting and supplier return posting atomically update stock movements, on-hand balances, source documents and audit events. Posted source documents cannot be rewritten; duplicate source movements are rejected.
- Every business write is transactional and validated server-side.
- The current encrypted user database, its keyring entry, backups and customer data must not be opened, migrated, replaced or otherwise touched during implementation or CI.
- Migration tests use disposable in-memory or temporary databases only.
- No schema changes are made without a new additive migration and isolated migration tests.
- No changes are merged into `main` without explicit approval.
- Windows Defender and Smart App Control remain enabled; no security-control bypasses.
- LAN multi-computer mode, statutory tax/e-invoicing, full statutory accounting, automated bank-statement import, advanced backup/restore and production code signing remain later V1.0 work.

## Delivery gates

- Gate A: authentication/bootstrap and authorization tests pass.
- Gate B: customer, device and repair-order workflows persist and reload correctly.
- Gate C: basic inventory and dashboard use real database records.
- Gate D: frontend lint/build and Rust tests pass on the exact candidate commit.
- Gate E: Windows x64 NSIS preview installer builds and is tested in a disposable environment.
- Gate F: POS, payments, cash, bank reconciliation and date-range reporting pass Rust tests, Clippy, frontend CI and Windows x64 compilation on the exact candidate commit.

A gate is complete only when its exact-commit evidence is recorded. A branch, source file, or successful frontend-only build is not proof of a working MVP.
