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

## Phase 7 — LAN host/client and licensing
Implement the approved seven-calendar-day first-run trial and signed offline license lifecycle, including activation, transfer, reactivation, limited mode, and rollback/reinstall resistance. Separately implement explicit LAN Host configuration, authenticated pairing, TLS, authorization, protocol versioning, and device revocation. Keep the DB and database keyring on the Host. Implement reconnect and outcome-unknown/idempotent retry. Do not expose a listener before Host identity, enrollment, and authorization are ready. Benchmark increasing client counts. Exit: license adversarial tests and multi-client, partition, restart, security, and soak suites pass.

## Phase 8 — Windows platform hardening and release candidate
V1.0 platform scope is Windows 10/11 x64 only; Linux is deferred to a later release and is not a V1.0 acceptance gate. Test clean install/upgrade/uninstall on both supported Windows versions, including offline installation and Smart App Control behavior. Complete code/installer signing, timestamping, SBOM, provenance, hashes, accessibility, localization, performance, backup/restore, security, and regression sweeps. Exit: all V1.0 P0/P1 requirements are VERIFIED or explicitly dispositioned and release evidence is complete.

## Sequencing constraints
- Do not build production screens against permanent mock data instead of domain services.
- Do not implement financial posting before money, tax, numbering, and refund policies are resolved.
- Do not expose a LAN listener before host authentication, pairing, and cross-process ownership are ready.
- Do not ship restore before backup integrity and key recovery are verified.
- Do not generate migrations until separate schema approval is recorded.


## Phase 12 — Actual repository audit, implementation completion, and defect correction

Status: in progress. This stage combines the repository comparison/audit and implementation-completion work into one continuous stage; code presence is not treated as acceptance proof.

Current verified observations:
- Authentication, employee management, customer/device/repair, inventory, purchasing, POS/finance, scheduled backup, and dashboard data services exist in the repository.
- Repair part consumption is connected to the stock movement ledger and guarded by permissions, repair status, available stock, and an idempotency key.
- Supplier bills can be linked to a purchase order and are capped against aggregate posted receipt value. This is not a line-level three-way match; supplier returns are not yet netted against the cap. A detailed additive design for supplier bill lines, PO/receipt provenance, and post-invoice supplier credit notes is recorded in `docs/design/supplier-credit-note-three-way-matching.md`; implementation and migration tests remain open.
- Dashboard figures are database-backed and domain permission checked. Dashboard cards and the create-repair shortcut are now hidden when the corresponding permissions are absent.
- The requirements traceability matrix and project README/MVP implementation gates have been refreshed to describe the current code and remaining evidence gaps.
- Runtime licensing and LAN Host/Client are still not implemented. Their approved designs do not count as runtime functionality.
- Supplier GRNI accrual, supplier-specific pre-invoice return reversal, bill clearing, over-return rejection, and duplicate supplier-return posting rejection are implemented and passed Rust/Windows/Frontend CI on code commit `5766c3c865dd9ce974c6482f4845d42815d8c77a`. The traceability matrix records the exact run IDs.
- Current Windows x64 CI compile and source-level test results do not replace Windows 10/11 install, update, Smart App Control, offline, or restore acceptance tests.

Exit criteria:
- All P0 workflows implemented and covered by direct backend, integration, concurrency, and failure-path tests.
- No unresolved financial policy or data-integrity ambiguity.
- Licensing and LAN runtime completed and independently security-reviewed.
- Windows 10/11 x64 install/upgrade/uninstall, offline, backup/restore, and release-signing evidence retained.
- Every remaining requirement is VERIFIED, BLOCKED with a documented dependency, or explicitly deferred by the owner.


## Supplier credit-note schema foundation — 2026-12-25
- Added additive migration `20261225000100_supplier_credit_notes.sql` (schema version 14) for supplier bill/return line provenance and supplier credit-note documents.
- Existing aggregate rows remain explicitly unmatched; no retroactive line mapping is inferred.
- Runtime command implementation, balanced credit-note posting, payable/payment allocation behavior, UI, and integration tests remain open. The migration is not a completed supplier credit-note workflow.


### Supplier credit-note schema status (2026-12-25)
- Schema version 16 now includes nullable source-line provenance and supplier credit-note header/line tables.
- Posting-time database guards revalidate supplier/bill identity, currency and FX snapshot, source receipt, cumulative credited quantity, and monetary/base amounts. Draft notes are rechecked at posting so multiple drafts cannot independently exceed the same source bill-line balance.
- Runtime create/list/post commands, balanced Dr AP / Cr Inventory journal entries, supplier payment/credit balance treatment, return stock movement, UI, and integration tests are not implemented. Treat this as a database foundation only.
- No CI runs were returned for the current migration head; SQL migration execution and all CI acceptance remain pending.

- Schema version 16 adds exact source-bill-line ownership checks on credit-note line insertion and posting. A same-supplier line from a different bill is explicitly rejected. A disposable-SQLite regression test now covers this cross-bill case; it is not yet CI-verified. A second regression scenario verifies that cumulative quantity/amount limits are rechecked when a second draft is posted after an earlier credit note has posted; CI is pending.
