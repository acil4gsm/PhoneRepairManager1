# Phone Repair Manager

A Windows desktop application in active development for small and medium phone-repair shops.

> **Development status:** this is an active MVP implementation branch, not a production release. It includes working service-backed screens and backend workflows for customers, devices, repairs, inventory, purchasing, POS/finance, employees, dashboard reporting, and encrypted backup/restore staging. However, multiple end-to-end acceptance suites, licensing, LAN Host/Client, production installer hardening, and Windows 10/11 installation and recovery drills remain incomplete. Do not use this build with real shop operations or customer data.

## Product direction

The V1.0 product is intended to support:

- **Standalone mode:** one computer operating fully offline.
- **LAN multi-computer mode:** a designated host computer owns the backend and authoritative database; client computers connect to that host over the shop LAN. The database itself is not shared over a network file share, and peer-to-peer database replication is not part of the design.
- Arabic, English, and French, including right-to-left layout for Arabic.
- Algerian dinar display (`د.ج` in Arabic and `DA` in English/French).
- Phone/tablet repair workflows, inventory, purchasing, sales/POS, invoices/receipts, customers, reporting, QR/barcode workflows, employee accounts, roles, and audit history.

These are V1.0 product targets; they should not be interpreted as already implemented features.

## Current implementation snapshot

- React 19 + TypeScript + Vite + Tailwind CSS v4 frontend, hosted by a Tauri 2 Windows desktop application.
- Rust/SQLx integration with a vendored SQLCipher-enabled SQLite driver and OS credential-store-backed database key lifecycle.
- Twenty-two ordered SQL migrations currently define application metadata, authentication/RBAC, customers/devices/repairs/inventory, purchasing/receipts/returns, POS/sales, finance allocations, cash over/short, and bank reconciliation.
- First-run protected Super Admin, Argon2id password hashing, opaque sessions with 30-minute idle expiry, failed-login audit records, backend permission checks, and employee administration.
- Database-backed customer, device, repair-order, inventory, supplier, purchase-order, receipt, supplier-return, employee, and finance workflows.
- Repair part consumption is linked to the immutable inventory movement ledger, uses an idempotency key, and is restricted to active in-repair orders with sufficient stock.
- POS sales, immutable invoice snapshots, payment allocations, customer advances, customer credit notes/refunds, expenses, supplier bills/payments, cash sessions, bank reconciliation, and financial reports.
- Supplier credit notes support posting with inventory/AP effects, source-line provenance checks, and allocation of available credit to later bills for the same supplier. Allocations are idempotent and database-guarded against the source bill, excess credit, and excess target-bill balance.
- Supplier returns are tied to their originating purchase-order and receipt lines; database guards validate supplier/item/cost provenance and remaining received quantities.
- Receipt-backed supplier bills support line-level purchase-order/receipt matching. The server validates each posted receipt line, its originating purchase-order line, previously invoiced quantities, and posted supplier returns. The legacy aggregate compatibility path remains value-capped against posted receipts net of posted returns, but does not provide line-level matching.
- Dashboard aggregates are read from persisted database records and independently permission-checked by domain.
- Manual and scheduled encrypted backups, recovery-code setup, archive validation, retention, internal/external destination handling, missed-run catch-up, and staged restore workflows exist. Windows fault-injection and full restore acceptance drills remain outstanding.
- English, Arabic (RTL), and French translations are present across the current core workflows.

These are implementation observations, not a production-readiness claim. See the [requirements traceability matrix](docs/planning/v1-requirements-traceability-matrix.md) for gaps and evidence states.

## Requirements and support targets

- Windows 10 and Windows 11 (64-bit) only for V1.0.
- Windows 7 and Windows XP are not supported.
- Linux desktop builds are outside the V1.0 scope and are deferred to a possible later release.
- Node.js/npm for the frontend toolchain.
- Rust/Cargo, Visual Studio C++ Build Tools, Windows SDK, and WebView2 prerequisites for Windows development and packaging.

Windows Defender, Smart App Control, and other platform security controls must not be disabled as an installation requirement.

## Development

Install frontend dependencies:

```bash
npm ci
```

Run the frontend development server:

```bash
npm run dev
```

Run the unit tests:

```bash
npm test
```

Run frontend checks:

```bash
npm run lint
npm run build
```

Run the real Windows Tauri desktop UI smoke test (requires the Rust toolchain and a Windows desktop session):

```powershell
npm install --prefix e2e --no-package-lock
npm test --prefix e2e
```

The `e2e/` suite uses WebdriverIO with the Tauri service and exercises first-run Super Admin creation, successful and rejected login, Super Admin navigation visibility, and navigation across all current workspace pages. It launches the compiled desktop executable and uses a disposable GitHub-hosted Windows runner database in CI. The E2E package pins its direct tooling versions; transitive npm dependencies are currently resolved at install time because a separate E2E lockfile has not yet been checked in. A newly added suite is not considered passed until its Windows Actions run completes successfully.

Run Rust checks:

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo test --locked --manifest-path src-tauri/Cargo.toml --all-targets
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

Normal build/test workflows use GitHub-hosted standard runners for frontend checks, Rust tests, and Windows x64 compilation. A manual, one-off pre-publication Git-history secret audit uses the repository-scoped self-hosted Windows runner. A successful CI compile is not a substitute for testing the installer and application on supported Windows 10 and Windows 11 systems.

## Security and data boundaries

- Real user databases, database backups, credential-store contents, encryption keys, signing keys, installers, and build outputs must never be committed.
- Migration tests must use disposable databases. Never run development migrations against a user's real database during implementation or CI.
- Keep database files local to the host machine in LAN mode; clients must use the application service boundary.
- Never weaken platform security settings to work around build or installation issues.
- No production credentials, signing keys, recovery codes, or customer data belong in source control or CI logs.

## Work remaining before V1.0

- Implement the approved seven-calendar-day trial and signed offline license lifecycle; no runtime licensing module is present yet.
- Implement LAN Host/Client networking, TLS identity, device enrollment/revocation, and multi-client consistency; the current repository contains the protocol design but no LAN runtime.
- Retire the legacy aggregate supplier-bill compatibility path when no older clients require it; the current UI uses receipt-line matching and rejects quantities already invoiced or returned. Continue expanding supplier credit-note and allocation acceptance coverage.
- Expand the initial desktop UI smoke suite into full browser-rendered repair, inventory, purchasing, POS, cash, and permission-matrix E2E coverage. Current Rust cross-module tests continue to verify backend commands and database invariants separately.
- Complete backup/restore fault-injection and real Windows 10/11 restore drills.
- Complete barcode/QR and printing workflows, role/permission matrix coverage, and end-to-end localization/accessibility tests.
- Complete Windows 10/11 clean install, upgrade, uninstall, offline, Smart App Control, code-signing, and release-provenance validation.

## Verification

CI results apply only to the exact commit and workflow run shown in GitHub Actions. Historical results must not be treated as evidence for the current branch. The MVP acceptance gates and evidence requirements are tracked in `MVP-IMPLEMENTATION.md`.

## License

No license has been declared yet.
