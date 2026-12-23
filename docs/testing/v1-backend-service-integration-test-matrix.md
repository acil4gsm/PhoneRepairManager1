# V1.0 Backend Service Integration Test Matrix

**Status:** Test design only. It does not claim the services or business workflows are implemented.

## 1. Test layers

1. Unit: validation, state machines, money/quantity arithmetic, permission predicates, serialization.
2. Service integration: service + SQLx + disposable encrypted SQLCipher database.
3. Command boundary: Tauri command/API authorization, validation, redaction, error mapping.
4. LAN protocol: TLS, enrollment, authentication, compatibility, idempotency, disconnect/reconnect.
5. End-to-end: realistic workflows across UI, services, database, printing/exports where implemented.
6. Resilience/security: concurrency, process crash, corruption, backup/restore, hostile input, permission bypass.
7. Release: exact signed binaries, SBOM/provenance, Windows 10/11 and supported Linux targets.

## 2. Service coverage matrix

| Service area | Core success path | Negative/integrity path | Concurrency/recovery path |
|---|---|---|---|
| Identity/session | first Super Admin setup, login, session refresh | bad credentials, disabled user, expired/revoked session | simultaneous setup; prevent loss of sole Super Admin |
| Authorization | role grants and direct grants | denied operation despite forged UI state | concurrent role revoke and mutation; authorization rechecked at commit |
| Customers/devices | create, search, attach device | duplicate/invalid identifiers, privacy redaction | simultaneous customer/device edits |
| Repairs | receive, quote, approve, work, ready, deliver | invalid state jump, stale quote approval | two technicians transition same ticket; optimistic conflict |
| Catalogue/barcodes | create product, add aliases, scan | duplicate normalized barcode/SKU | concurrent barcode insert and product archive |
| Inventory | receipt, transfer, adjustment, sale issue | negative stock, invalid source/destination | simultaneous sales against last unit; no oversell |
| Purchasing | PO, partial receipt, close | over-receipt without exception | duplicate receipt submission |
| POS/sales | cart, price, discount, issue document | invalid discount, stale price, unauthorized override | same idempotency retry; concurrent stock contention |
| Payments | receive, allocate, reconcile | allocation overrun, invalid method/state | duplicate terminal callback; lost response retry |
| Refunds | partial/full refund | refund over remaining balance | two simultaneous refunds cannot exceed original |
| Cash | open, movement, count, close | close with missing required count | concurrent cash operations and close |
| Documents | issue, print/export snapshot | duplicate number, template injection | concurrent numbering; sequence never reused |
| Audit | append event and query history | missing actor/context; secret leakage | event committed atomically with mutation; tamper-evidence test |
| Backup/restore | encrypted backup and verified restore | wrong recovery password, truncated archive | backup versus writes; restore versus owner lock |
| LAN | pair, authenticate, request | invalid cert, revoked client, incompatible protocol | disconnect during commit; retry returns same outcome |

## 3. Cross-cutting assertions

- All mutations pass through service authorization, even when command/API is invoked directly.
- Every mutation documents transaction ownership, invariants, idempotency scope, conflict behavior, and audit event.
- Money and quantities never use floating-point persistence or arithmetic that silently loses precision.
- Host timestamps and document numbers are authoritative in LAN mode.
- Error messages are stable, localized at the UI boundary, and do not leak SQL, key material, passwords, stack traces, or customer data.
- Logs and audit records distinguish actor, device, request, and correlation ID without storing secrets.
- Foreign keys are enabled on every SQLite connection; integrity checks run at defined lifecycle/recovery gates.
- Tests use disposable encrypted databases and synthetic fixtures only. No production database is used as a test fixture.

## 4. Deterministic failure injection

Inject failures before and after each durable boundary: transaction begin, row writes, document sequence allocation, commit, outbox enqueue, response serialization, network send, backup snapshot completion, archive finalization, migration checkpoint, and restore replacement. For each case assert either no commit or one recoverable committed result; never accept ambiguous duplicate effects.

## 5. Performance and scale evidence

Prepare small, medium, and stress datasets based on documented shop profiles. Measure:
- cold/warm startup and database open;
- barcode lookup and POS item addition;
- repair queue and customer/device history;
- sale/receipt/refund write latency under contention;
- report and audit query latency;
- backup/restore duration and archive size;
- LAN throughput, p50/p95/p99 latency, disconnect recovery, and host resource usage.

Publish workload generator, hardware, OS, dataset size, concurrency, repetitions, raw results, and thresholds. Do not advertise a supported client count or performance target until repeatable results support it.

## 6. CI gates

- Format, lint, typecheck, unit tests, frontend build.
- Rust formatting, clippy, unit/integration tests, dependency/security audit.
- SQLCipher-enabled disposable DB integration suite.
- Windows 10 and 11 build/test matrix and supported Linux matrix.
- Process-level locking and crash-recovery tests.
- LAN protocol contract and TLS tests.
- Migration upgrade tests from each supported schema.
- Backup/restore and tamper-evidence tests.
- Release artifact hash, SBOM, provenance, signing and installer verification.

A passing frontend-only workflow proves only the checks it actually runs. It is not evidence of Rust/backend, SQLCipher, LAN, migration, backup, signing, or full product acceptance.

## 7. Evidence and traceability

Every test result records commit SHA, workflow/run ID, OS/image, toolchain versions, test dataset version, test case ID, result, logs, and artifact hashes. Link each requirement in the traceability matrix to one or more tests and define the minimum evidence required for VERIFIED. Preserve failed and superseded reports; never rewrite history to make a gate appear green.

## 8. Release exit criteria

No V1.0 release candidate until all mandatory requirements are implemented, reviewed, and evidenced; critical/high security findings are resolved or formally accepted; upgrade/restore drills pass; Windows 10/11 and supported Linux packaging pass; installer signing and Smart App Control/reputation validation are performed; and exact release artifacts are traceable to a protected source commit.
