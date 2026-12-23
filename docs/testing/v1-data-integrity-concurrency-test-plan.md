# V1.0 Data Integrity and Concurrency Test Plan

Status: proposed test specification. All destructive, crash, and recovery tests use disposable encrypted databases, synthetic data, and fresh test keys only. Never target a user's live database, key store, or backup.

## Environment rules
- Isolated temporary directories and fresh encryption keys.
- At least two independent app processes for cross-process tests and multiple LAN clients for host/client tests.
- Record build SHA, OS, database/SQLCipher versions, seed, client count, timings, and resource usage.
- Inject crashes only in disposable environments.
- A skipped test is not a pass. Preserve synthetic failure evidence.

## Test matrix
| ID | Scenario | Required invariant |
|---|---|---|
| DI-01 | Two cashiers sell the last unit simultaneously | At most one sale posts; stock never violates approved policy |
| DI-02 | Two clients edit one repair quote | Stale revision rejected or reconciled; no silent overwrite |
| DI-03 | Duplicate checkout / network retry | Same idempotency key returns original result; no duplicate sale/payment/stock/document |
| DI-04 | Repeated payment request | One payment ledger entry |
| DI-05 | Concurrent invoice-number allocation | Unique transactional sequence; issued numbers never reused |
| DI-06 | Crash before transaction commit | Full rollback; no partial business state |
| DI-07 | Crash after commit but before response | Retry discovers committed outcome without duplicate posting |
| DI-08 | Cash session closes during sale | Serialization includes sale before close or rejects it after close |
| DI-09 | Two approvals for same refund/adjustment | At most one approval/post; duplicate is idempotent |
| DI-10 | Receipt and sale overlap | Stock ledger and on-hand projection reconcile |
| DI-11 | Duplicate device serial | Constraint rejects duplicate within approved uniqueness scope |
| DI-12 | Client disconnects during posting | Outcome reported as unknown/pending; retry uses same key |
| DI-13 | Host stops during client work | No client becomes alternate authoritative writer |
| DI-14 | Host restarts while clients retry | Committed work remains discoverable; uncommitted work rolls back |
| DI-15 | Two host processes open same DB | Cross-process ownership lock prevents unsafe dual ownership |
| DI-16 | Backup during write-heavy workload | Consistent, verifiable snapshot |
| DI-17 | Restore interrupted at every stage | Active DB remains intact until verified atomic activation |
| DI-18 | Disk full / permission failure | No false success; safe rollback/failure and actionable diagnostics |
| DI-19 | Client clock skew | Host timestamps and ordering remain authoritative |
| DI-20 | Audit write failure during sensitive mutation | Explicit fail-closed policy; no unaudited high-risk success |
| DI-21 | Long read concurrent with writes | No corruption/deadlock; bounded latency and documented retry |
| DI-22 | Retention races with backup verification/restore | In-use backup is not deleted |
| DI-23 | LAN client protocol mismatch | Incompatible client rejected before mutation |
| DI-24 | Host unavailable for new transaction | Client does not report queued/uncommitted mutation as success |

## Cross-process and LAN requirements
- A process-local mutex cannot coordinate multiple app processes. Specify and test OS/database-level ownership locking with crash recovery.
- In LAN mode the host is the only writer and source of truth. Clients use authenticated and authorized service calls; no peer replication.
- Define deadlines, retry classification, idempotency retention, and duplicate-response behavior.
- Test host restart, network partition, sleep/resume, duplicate requests, slow clients, and rolling client upgrades.
- Measure throughput and tail latency at increasing client counts. Publish tested capacity, not an arbitrary device cap.
- Maintenance, backup, and restore locks must coordinate with normal operations and all processes.

## Acceptance gates
- Zero duplicate posted sales, payments, stock movements, or document numbers in the stress suite.
- Zero prohibited negative-stock outcomes.
- Zero integrity-check failures after crash/recovery tests.
- Every committed operation is discoverable after restart; no uncommitted operation appears committed.
- Sensitive mutations satisfy the defined audit fail-closed policy.
- No cross-process double ownership of the authoritative DB.
- Performance reports include p50/p95/p99, throughput, error rates, and resource usage at each client load. Set SLOs only after reproducible baselines.

## Execution order
1. Unit tests for constraints, state transitions, idempotency, and authorization.
2. Integration tests on encrypted disposable DBs.
3. Process crash and lock tests.
4. Multi-client LAN integration tests.
5. Backup/restore and lifecycle fault injection.
6. Sustained load and soak tests.
7. Repeat on supported Windows 10/11 and supported Linux distributions.

Every report includes exact commit SHA, environment manifest, test commands, outcomes, skipped tests, logs, and rerun evidence.
