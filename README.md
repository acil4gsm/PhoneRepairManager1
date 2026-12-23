# Phone Repair Manager

A Windows desktop application in active development for small and medium phone-repair shops.

> **Development status:** this is an MVP implementation branch, not a production release. The backend foundations now include encrypted SQLite storage, authentication/session handling, role and permission schema, audit records, core customer/device/repair/inventory tables, and manual backup/restore staging. The shop-facing CRUD screens and end-to-end workflows are still incomplete. Do not use this build with real shop operations or customer data.

## Product direction

The V1.0 product is intended to support:

- **Standalone mode:** one computer operating fully offline.
- **LAN multi-computer mode:** a designated host computer owns the backend and authoritative database; client computers connect to that host over the shop LAN. The database itself is not shared over a network file share, and peer-to-peer database replication is not part of the design.
- Arabic, English, and French, including right-to-left layout for Arabic.
- Algerian dinar display (`د.ج` in Arabic and `DA` in English/French).
- Phone/tablet repair workflows, inventory, purchasing, sales/POS, invoices/receipts, customers, reporting, QR/barcode workflows, employee accounts, roles, and audit history.

These are V1.0 product targets; they should not be interpreted as already implemented features.

## Current implementation snapshot

- React 19 + TypeScript + Vite + Tailwind CSS v4 frontend.
- Tauri 2 desktop application shell.
- Rust/SQLx SQLite integration using a vendored SQLCipher-enabled `sqlx-sqlite` crate.
- Database encryption key provisioning through the operating-system credential store.
- Process coordination and orderly database-pool shutdown.
- Three additive SQL migrations: application metadata; authentication, roles, permissions, sessions, login attempts and append-only audit events; and core customer, device, repair-order and inventory records.
- Rust-side first-run Super Admin bootstrap, Argon2id sign-in, session validation/logout, and permission checks.
- Initial customer/device/repair/inventory data model and isolated migration tests.
- Manual encrypted backup creation, archive validation, staged restore, and startup recovery foundations.
- One-time automatic-backup recovery-code setup and protected derived-key storage groundwork. Automatic archive generation, scheduling, retention, external-destination fallback, and catch-up processing are not yet complete.
- Dashboard and Settings screens; the full shop-facing CRUD screens and end-to-end business workflows remain in progress.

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

- Complete customer, device, repair, inventory, purchasing, sales/POS, payments, cash, invoice/receipt, and reporting workflows.
- Complete automated backup creation, schedule, retention, fallback, and recovery testing.
- Complete LAN host/client networking and security.
- Complete licensing, installer/release hardening, code signing, updates, documentation, and supported-OS acceptance testing.

## Verification

CI results apply only to the exact commit and workflow run shown in GitHub Actions. Historical results must not be treated as evidence for the current branch. The MVP acceptance gates and evidence requirements are tracked in `MVP-IMPLEMENTATION.md`.

## License

No license has been declared yet.
