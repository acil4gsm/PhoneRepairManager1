# Phone Repair Manager

A desktop application foundation for phone-repair shops, combining repair-workflow management, inventory, sales/POS, customer records, and reporting in a multilingual interface.

> **Development status:** this repository is an early implementation baseline, not a V1.0 release. The current application shell includes the dashboard/settings UI, Arabic/English/French localization, calendar utilities, SQLCipher-backed SQLite initialization, OS credential-store key handling, and a read-only database-health command. Most business screens are still placeholders. Do not use this build as a production shop-management system.

## Product direction

The V1.0 product is intended to support:

- **Standalone mode:** one computer operating fully offline.
- **LAN multi-computer mode:** a designated host computer owns the backend and authoritative database; client computers connect to that host over the shop LAN. The database itself is not shared over a network file share, and peer-to-peer database replication is not part of the design.
- Arabic, English, and French, including right-to-left layout for Arabic.
- Algerian dinar display (`د.ج` in Arabic and `DA` in English/French).
- Phone/tablet repair workflows, inventory, purchasing, sales/POS, invoices/receipts, customers, reporting, QR/barcode workflows, employee accounts, roles, and audit history.

These are product targets; they should not be interpreted as already implemented features.

## Current implementation snapshot

- React 19 + TypeScript + Vite + Tailwind CSS v4 frontend.
- Tauri 2 desktop application shell.
- Rust/SQLx SQLite integration using a vendored SQLCipher-enabled `sqlx-sqlite` crate.
- Database encryption key provisioning through the operating-system credential store.
- A process-local database lifecycle gate and orderly-exit pool shutdown path.
- One bundled initial migration, which currently creates only the `app_info` schema-version record.
- One read-only Tauri command for database health diagnostics.
- Dashboard and Settings are implemented; the other navigation destinations remain placeholders.

Authentication/RBAC, operational business tables, complete CRUD workflows, LAN services, backup/restore, and production release packaging remain to be implemented and validated.

## Requirements and support targets

- Windows 10 and Windows 11 (64-bit) only for V1.0.
- Windows 7 and Windows XP are not supported.
- Linux desktop builds are outside the V1.0 scope and are deferred to a possible later release.
- Node.js/npm for the frontend toolchain.
- Rust/Cargo, Visual Studio C++ Build Tools, Windows SDK, and WebView2 prerequisites for Windows development and packaging.

Security controls such as Windows Defender and Smart App Control must not be disabled as an installation requirement.

## Development

Install frontend dependencies:

```bash
npm ci
```

Run the frontend development server:

```bash
npm run dev
```

Run the dependency-free Node test suite:

```bash
npm test
```

Run frontend production checks after dependencies are installed:

```bash
npm run lint
npm run build
```

Run Rust tests from the Tauri project directory on the supported Windows development environment:

```powershell
cd src-tauri
cargo test
```

Use the Tauri CLI/build workflow for the Windows NSIS installer. A successful frontend test run alone does not establish desktop release readiness.

## Security and data boundaries

- Real user databases, database backups, credential-store contents, encryption keys, signing keys, installers, and build outputs must never be committed.
- SQL schema changes and migrations require a separately reviewed and approved migration/recovery plan. Do not add or run migrations against user data as an incidental part of unrelated work.
- Keep database files local to the host machine in LAN mode; clients must use the application service boundary.
- Never weaken platform security settings to work around build or installation issues.

## Verification status of this snapshot

The current source snapshot's Node test suite was previously reported as 20 passed, 0 failed. That historical result is not a verification of the current branch. Rust compilation/tests, frontend production build, ESLint, native Windows packaging, and GUI/WebView visual checks must be run and recorded for the exact commit being evaluated.

## License

No license has been declared yet.
