# V1.0 Cross-Process Database Coordination and Lifecycle Lock

**Status:** Design proposal. The existing in-process lifecycle gate and key-manager lock are not, by themselves, proof of whole-database cross-process exclusion.

## 1. Problem and invariants

Two application instances on one computer must not race startup migrations, restore, backup finalization, key lifecycle, or shutdown. A process-local mutex protects only threads in that process. A key-manager lock that protects key creation does not automatically serialize database ownership.

Required invariants:
- At most one process may perform exclusive lifecycle operations (migration, restore, key initialization/rotation, database replacement).
- Normal concurrent application instances are either explicitly rejected or supported through a deliberate multi-process connection model. V1.0 default recommendation: one owning application process per database installation.
- A crashed process must not leave a permanently stale lock.
- A lock must never be "stolen" solely because a PID appears absent; PID reuse and remote-host ambiguity exist.
- Lock acquisition failure must fail closed, with no database writes.
- Lock order is documented and consistent across startup, backup, restore, migration, and shutdown.

## 2. Recommended primitive

Use OS-managed, automatically released exclusive primitives:
- Windows: named mutex with a stable installation-scoped name in an appropriate namespace and restrictive ACL; handle abandoned mutex state explicitly and verify database state before proceeding.
- Linux: advisory exclusive file lock (for example flock) on a lock file inside a protected application data directory; hold the file descriptor for the entire ownership interval.
- If additional supported platforms are introduced, select and test their native primitive rather than assuming Unix behavior is portable.

The lock file is a rendezvous/diagnostic object, not the lock itself. Never delete and recreate a lock file while another process may hold a lock on its inode. Use stable installation identity and a versioned lock-name derivation; do not put usernames, passwords, keys, or customer data in lock names.

## 3. Lock scopes

| Scope | Exclusive? | Lifetime |
|---|---|---|
| Database owner | yes | from before key/database initialization through pool shutdown |
| Migration/restore | exclusive owner already held | maintenance operation |
| Backup snapshot | coordinated read/snapshot lock or SQLite backup API | snapshot creation and consistency verification |
| Key initialization/rotation | exclusive owner + key-specific serialization | complete key lifecycle |
| Ordinary DB transaction | SQLite/SQLx transaction and busy timeout policy | transaction lifetime |
| LAN host authority | single host process owns authoritative DB | host service lifetime |

Avoid holding an exclusive global lock during long-running compression, upload, or unrelated UI work after a consistent snapshot has been produced.

## 4. Startup and shutdown protocol

1. Resolve canonical data directory and installation ID; reject ambiguous paths/symlink or reparse-point escapes where relevant.
2. Acquire the OS lifecycle lock before checking or creating key/database state.
3. If lock is already owned, show a clear message and exit or offer a safe focus-existing-instance action only if single-instance IPC is implemented and authenticated.
4. If the OS reports an abandoned mutex, record the recovery condition, run SQLite integrity and migration-state checks, and require backup/recovery if uncertainty remains.
5. Initialize key only under the established lock and existing key policy.
6. Open pool, apply connection pragmas consistently, verify schema, then publish "ready".
7. On shutdown, stop accepting new commands, drain in-flight operations, close pool, flush required audit/outbox state, release lock last.
8. If shutdown cannot drain safely, do not release ownership while background DB work may continue.

## 5. Backup and restore interaction

Backup must coordinate with write activity and use SQLite's supported consistent snapshot mechanism. Do not rely on copying the main DB file while WAL writes may exist. Restore requires exclusive owner lock, all DB handles closed, validated staging copy, atomic same-volume replacement where supported, and post-replacement integrity verification. WAL/SHM sidecars must be handled by a documented SQLite-safe procedure; never delete sidecars while another process may be using them.

## 6. Lock ordering

Recommended global order:
1. installation lifecycle lock;
2. key lifecycle lock, if needed;
3. database maintenance gate;
4. database transaction/connection resources.

No code path may acquire these in reverse order. Background backup jobs must request coordination through the same lifecycle coordinator rather than bypassing it.

## 7. Diagnostics and security

Log operation type, process instance ID, acquisition outcome, duration, and recovery classification. Do not log key material, passwords, raw lock tokens, or sensitive filesystem paths beyond approved diagnostics. Restrict lock directory permissions to the current user/service identity. Do not accept client-supplied PID or lock metadata as proof of ownership.

## 8. Required tests

- Two processes start simultaneously: exactly one obtains ownership.
- Second process cannot initialize a key, migrate, restore, or write.
- Owner exits normally: next process can acquire.
- Owner is force-killed: OS releases lock; next process detects and validates recovery state.
- Windows abandoned mutex behavior and Linux process/file-descriptor lifecycle are tested independently.
- PID reuse, stale diagnostic file, permissions failure, read-only directory, path alias/symlink, and network filesystem behavior are tested.
- Backup/restore cannot overlap migration or key rotation.
- Shutdown drains in-flight commands before releasing lock.
- No deadlock under concurrent backup request, shutdown, and maintenance request.

## 9. Platform caveats

Advisory file locks and named mutexes have different semantics. Network filesystems, roaming profiles, removable media, and multiple OS sessions require explicit support decisions and tests. V1.0 should keep the authoritative DB on a supported local filesystem of the host; LAN clients use the application protocol, not a shared network drive.
