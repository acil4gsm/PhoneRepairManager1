# V1.0 Acceptance Gates and Evidence Plan

Status: proposed release checklist, not a claim that V1.0 is complete or approved for release.

## Gate 0 — Scope and decision freeze
- [ ] Confirm offline standalone and host/client LAN modes.
- [ ] Confirm one authoritative host DB in LAN; no peer replication.
- [ ] Confirm Windows 10/11 only and document supported Linux distributions.
- [ ] Confirm English, Arabic RTL, French, and DZD display conventions.
- [ ] Resolve money, tax, quantity, serial, numbering, cash, privacy, and audit decisions.
- [ ] Approve roles and permission thresholds.
- [ ] Approve schema proposal and migration plan separately before implementation.

Evidence: approved decision register, architecture baseline, compatibility matrix, traceability map.

## Gate 1 — Security foundation
- [ ] First-run Super Admin provisioning and protected identity invariants.
- [ ] Argon2id password hashing and safe credential lifecycle.
- [ ] Backend authorization for every sensitive operation; deny by default.
- [ ] 30-minute idle timeout; failed attempts logged without automatic lockout.
- [ ] Encrypted database key acquisition and fail-closed missing-key behavior.
- [ ] Cross-process ownership lock.
- [ ] Audit coverage, tamper-evidence strategy, and verification tests.
- [ ] LAN authentication, pairing, transport security, and revocation.

Evidence: threat model, security tests, audit verification, dependency/build manifest.

## Gate 2 — Data and workflow correctness
- [ ] Approved schema/migrations tested on fresh and upgrade paths using disposable encrypted DBs.
- [ ] Repair lifecycle, quotes, approvals, parts, completion, and customer notifications verified.
- [ ] POS sale, discount, payment, refund, receipt, and stock posting verified.
- [ ] Purchasing, receiving, serial tracking, counts, adjustments, and costing verified.
- [ ] Cash session, close, reconciliation, variance approval, and reporting verified.
- [ ] Idempotency and optimistic concurrency enforced.
- [ ] Document numbering and immutable issued snapshots verified.
- [ ] No critical unresolved workflow-to-data mismatch.

Evidence: requirement-to-test traceability, integration report, migration report, reconciliation checks.

## Gate 3 — Backup, restore, and resilience
- [ ] Manual and scheduled backups with independent recovery password.
- [ ] Partial-file staging, integrity verification, atomic/no-overwrite finalization.
- [ ] Internal/external destination behavior and retry policy.
- [ ] Retention and race-safe cleanup.
- [ ] Restore verifies integrity and current encryption protection before activation.
- [ ] Crash, disk-full, permission, host-loss, and interrupted-restore tests pass.
- [ ] Uninstall preserves backups by default; explicit deletion documented.

Evidence: backup/restore matrix, synthetic backup verification, recovery runbook, retention logs.

## Gate 4 — UX, localization, and devices
- [ ] Complete workflows use real services, not demo/static data.
- [ ] POS optimized for keyboard/scanner and fast checkout.
- [ ] Barcode/QR generation and scanning tested for products, repairs, and documents.
- [ ] Arabic RTL, mixed-direction identifiers, date/number/currency formatting verified.
- [ ] English and French reviewed; no missing translation keys.
- [ ] Printing layouts verified for supported paper sizes/printers.
- [ ] Accessibility, keyboard navigation, validation, loading/error/empty states verified.
- [ ] No placeholder page or demo-data label in a workflow claimed complete.

Evidence: screenshot/video set, localization audit, scanner/printer compatibility, usability notes.

## Gate 5 — Platform, performance, and packaging
- [ ] Windows 10 and Windows 11 clean install/upgrade/uninstall tests.
- [ ] Supported Linux install/upgrade/uninstall tests.
- [ ] No downgrade of Rust, Tauri, WebView2, SQLCipher, or security dependencies.
- [ ] Standalone offline operation tested with network disabled.
- [ ] LAN tested with segmentation, reconnects, and host restart.
- [ ] Performance measured at increasing client counts; publish tested capacity and SLOs.
- [ ] Code/installer signing, timestamping, and Smart App Control/reputation validation completed before compatibility claims.
- [ ] SBOM, dependency audit, artifact hashes, provenance, and release notes generated.
- [ ] Release artifacts reproducible or deviations documented.

Evidence: CI for exact release SHA, platform reports, signed artifact hashes, SBOM, performance report.

## Gate 6 — Release authorization
- [ ] All P0/P1 defects closed or explicitly accepted by a documented risk owner.
- [ ] No unresolved data-loss, security, financial-integrity, backup/restore, or LAN-authority defect.
- [ ] Final backup/restore drill completed on synthetic and approved staging data.
- [ ] Release candidate tested from clean install through end-to-end workflows.
- [ ] Version, migration compatibility, support matrix, recovery guide, and known limitations published.
- [ ] Explicit release approval recorded.

## Stop-ship conditions
Data corruption, duplicate financial posting, unauthorized privilege, broken encryption/key recovery, unverified restore, silent loss of committed work, cross-process double ownership, or LAN bypass of host authorization blocks release.

## Evidence integrity
Every report records exact commit SHA, app version, platform, environment, timestamp, workflow/test identity, result, skipped tests, and artifact hashes. Successful frontend documentation CI does not prove Rust correctness, desktop packaging, signing, LAN correctness, or V1.0 readiness. Preview artifacts are not release artifacts.
