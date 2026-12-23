# V1.0 UI Feature Implementation Map

Status: proposed frontend delivery map based on the prototype shell. No frontend files are modified and no schema change is authorized.

## Current frontend baseline
The application has a shared Sidebar/Header/PageRenderer shell, a Dashboard using static demo data, Settings, and placeholder routes for other pages. Business state must become service-backed; frontend state is never authoritative.

## Shared shell
- Retain navigation, theme, mode, locale, business calendar, notifications, and global search.
- Add authenticated user/session context and permission-derived navigation.
- Navigation visibility is UX only; backend authorization remains mandatory.
- Add global handling for expired session, host unavailable, maintenance, conflict, and integrity failure.
- Preserve keyboard navigation, accessible focus, loading, empty, validation, and retry states.

## Feature map
| Area | Screens / flows | Required service | Key acceptance |
|---|---|---|---|
| Authentication | First-run, sign-in, expiry, sign-out | Identity/session | No secret persistence; safe expiry |
| Dashboard | Daily summary, repair queue, sales, low stock, cash alerts | Reporting read models | No static demo metrics; correct date boundaries |
| Customers | Search, profile, devices, privacy | Customer/device | Scoped results; masked identifiers |
| Repairs | Intake, queue, diagnosis, quotes, approval, work, QC, delivery | Repair | State-aware actions, revision conflicts, QR ticket |
| POS | Scan/search, cart, customer, discount, tender, receipt | Catalog/POS/payment/document | Keyboard-first; explicit draft/post; no scan-to-post |
| Inventory | Catalogue, serials, locations, movement history, counts | Catalog/inventory | Reconciled balances; reason-coded adjustments |
| Purchasing | Suppliers, orders, partial receipts, returns | Purchasing/inventory | Ordered and received quantities distinct |
| Cash | Till open, movements, close, count, variance | Cash | Expected vs counted; approval path |
| Documents | Invoice, receipt, estimate, credit note, reprint | Document | Immutable historical rendering |
| Reports | Sales, payments, repairs, stock, margin, exports | Reporting/export | KPI definitions and export audit |
| Staff & roles | Users, role assignments, permission profiles | Identity/access | Protected Super Admin; audited grants |
| Backup/recovery | Schedule, destination, verify, restore wizard | Backup/recovery | Re-auth; verify before activation |
| Settings | Locale, theme, week, shop profile, devices | Configuration | Validated settings; no silent destructive changes |

## Data flow rules
- UI submits typed commands and displays typed responses; no SQL or direct DB path access.
- On transport ambiguity, show outcome unknown and retry with the same idempotency key.
- Optimistic edits carry expected revision and surface conflicts.
- Frontend cache is disposable and refreshed from authoritative service responses.
- Do not cache sensitive identifiers or credential/session secrets in local storage.
- In LAN mode, host unavailability blocks authoritative mutations.

## Localization and interaction
- Store locale-independent values; format DZD, dates, quantities, and identifiers at presentation.
- Arabic uses true RTL; mixed Latin identifiers and serials use bidi isolation.
- Translation keys are typed and complete in all supported languages.
- Printed documents need independent layout validation.
- Barcode/QR scan populates lookup context only; explicit user action confirms mutations.
- Scanner input must not hijack ordinary text fields.

## Delivery order
1. Authentication and permission-aware shell.
2. Customer/catalog foundation.
3. Repair workflow.
4. Inventory/purchasing.
5. POS/payment/cash/documents.
6. Reports and backup/recovery.
7. Localization, scanner/printer, accessibility, and E2E polish.

Every screen action maps to a documented service command and permission. Mutations provide loading, success, validation, conflict, and uncertain-outcome states as applicable. No production workflow relies on static demo data.
