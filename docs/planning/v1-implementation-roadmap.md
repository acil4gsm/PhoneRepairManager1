# V1.0 Implementation Roadmap

Status: proposed dependency-aware engineering sequence, not an implementation claim. Schema changes and migrations remain gated by separate explicit approval.

## Phase 0 — Baseline and decision closure
Freeze requirement IDs. Resolve money precision/rounding, tax, quantity scales, serial uniqueness, numbering, cash ownership, timezone, privacy retention, and role thresholds. Review LAN trust, audit anchor/key lifecycle, attachment encryption, and cross-process lock. Deliver approved decisions, threat model, service contracts, and schema proposal. Exit: no unresolved P0 domain decision.

## Phase 1 — Runtime and security foundations
Implement cross-process single-owner DB locking; typed application errors/results; secret-safe diagnostics; first-run identity bootstrap; Argon2id; sessions and idle expiry; protected Super Admin; backend authorization; audit contract and tamper-evidence verification. Test lock contention/crash, bootstrap, auth, session expiry, deny-by-default, and audit coverage. Exit: no business mutation endpoint without authorization and audit policy.

## Phase 2 — Data layer approval and implementation
Submit complete logical schema, dictionary, constraints/indexes, migration plan, rollback/recovery plan, and retention policy for owner approval. Only after separate approval, implement migrations and repositories. Test fresh install, upgrade, corruption, and recovery using disposable encrypted DBs. Exit: migrations verified on supported platforms; no live user DB used in tests.

## Phase 3 — Core catalog, customers, and repairs
Implement customer/device privacy model and catalog; repair state machine; quote revisions/approvals; assignments; checklists; attachment staging; inventory reservations and parts consumption linked transactionally to repair. Exit: complete repair E2E and stock reconciliation.

## Phase 4 — Inventory, purchasing, POS, and cash
Implement suppliers, purchase orders, partial receipts, movements, counts, adjustments, costing; then cart, pricing, checkout, split tenders, payment allocation, refunds, documents, and cash sessions. Add idempotency and optimistic concurrency to every mutation. Exit: atomic posting and concurrency/crash suites pass.

## Phase 5 — Documents, reporting, backup/recovery
Implement immutable document snapshots and transactional numbering; reconciled reports with KPI definitions and locale-aware boundaries; encrypted backup, verification, retention, restore staging, and atomic activation. Exit: restore drills and report reconciliation pass.

## Phase 6 — UX completion and hardware
Replace placeholders with real service-backed feature modules. Complete keyboard-first POS, barcode/QR, printing, Arabic RTL, English/French, and loading/empty/validation/conflict/offline/recovery states. Exit: all journeys trace to services/tests; no demo-only operational path.

## Phase 7 — LAN host/client
Add explicit host configuration, authenticated pairing, TLS, authorization, protocol versioning, and revocation. Keep DB/keyring on host. Implement reconnect and outcome-unknown/idempotent retry. Benchmark increasing client counts. Exit: multi-client, partition, restart, security, and soak suites pass.

## Phase 8 — Platform hardening and release candidate
Test Windows 10/11 and supported Linux clean install/upgrade/uninstall. Complete code/installer signing, timestamping, SBOM, provenance, hashes, accessibility, localization, performance, backup/restore, security, and regression sweeps. Exit: all P0/P1 requirements VERIFIED or explicitly dispositioned and release evidence complete.

## Sequencing constraints
- Do not build production screens against permanent mock data instead of domain services.
- Do not implement financial posting before money, tax, numbering, and refund policies are resolved.
- Do not expose a LAN listener before host authentication, pairing, and cross-process ownership are ready.
- Do not ship restore before backup integrity and key recovery are verified.
- Do not generate migrations until separate schema approval is recorded.
