# V1.0 Database Migration, Upgrade and Recovery Plan

**Status:** Proposed lifecycle and release gate. This document authorizes no migration creation/execution, schema change, or access to a user's live database.

## 1. Ownership and compatibility

- The application release owns a monotonically increasing schema version and an immutable ordered migration set.
- A migration is identified by a stable ID, checksum, minimum supported source version, target version, and compatibility notes.
- The host is the sole migration owner in LAN mode. Clients never run migrations or connect to the database file.
- Standalone mode migrates its own local database after acquiring the exclusive cross-process database lifecycle lock.
- Never silently downgrade the database or run an older binary against a newer incompatible schema.
- Separate application version, schema version, backup format version, LAN protocol version, and configuration version.

## 2. Startup upgrade state machine

1. Resolve data directory and installation identity.
2. Acquire the exclusive lifecycle lock; if unavailable, fail safely with an actionable "database already in use" message.
3. Load the existing encryption key from the OS credential store. If an existing database is present but its key is missing/unavailable, stop; never generate a replacement key.
4. Open the encrypted database and validate cipher compatibility, integrity, foreign keys, and readable schema metadata.
5. Compare current schema version with the binary's supported range.
6. If current, validate required invariants and start services.
7. If upgrade is required, enter maintenance mode, prevent new business writes, drain active operations, and confirm there are no active backup/restore tasks.
8. Run preflight checks and create a verified, independently recoverable pre-upgrade backup using the approved backup design.
9. Apply only the exact pending migrations in deterministic order, each with a recorded checksum and transaction strategy.
10. Run post-migration integrity, FK, schema, data-invariant, and application compatibility checks.
11. Commit migration history and release maintenance mode only after all checks pass.
12. On failure, keep the app unavailable for writes and follow the recovery procedure; do not improvise a reverse migration.

## 3. Migration classes

| Class | Examples | Required strategy |
|---|---|---|
| Transactional additive | new nullable column, new table, index | transaction where engine supports it; lock and verify |
| Data backfill | normalized search column, derived field | resumable batches, checkpoint, deterministic transform |
| Constraint tightening | NOT NULL, uniqueness, FK | preflight duplicate/null scan; repair plan; then constraint |
| Table rebuild | type change, complex constraint | shadow table/copy/verify/swap; backup mandatory |
| Destructive/semantic | drop/rename data, reinterpreting money or status | separate owner approval, explicit compatibility window, tested restore path |
| Encryption/cipher transition | cipher settings/key rotation | independent cryptographic plan; never combine casually with business schema migration |

Each migration must declare whether it is atomic, resumable, reversible, or restore-only. "Down" scripts are not assumed safe: many data transformations are not losslessly reversible.

## 4. Failure and recovery policy

- If preflight fails, leave the original database untouched and report the exact blocker without exposing secrets.
- If a transactional migration fails before commit, roll back and verify the prior schema/integrity state.
- If a non-transactional or partially completed migration fails, keep maintenance mode and lock held; use the migration-specific recovery procedure.
- Preferred recovery for destructive or uncertain failure is restore of the verified pre-upgrade backup to a separate staging path, validate it, then perform an explicitly controlled replacement while no process can access either path.
- Never overwrite the only copy. Preserve failed database and logs for diagnosis subject to privacy policy.
- Do not automatically retry a failed migration unless its declared idempotent/resumable semantics and recovery state are verified.

## 5. Backup requirements before upgrade

The backup must include encrypted database content and all required metadata, with an independent recovery password/key workflow as specified in the backup design. Verify archive structure, authenticated integrity, record counts/invariants, and successful restore to a disposable location. A file copy of a live SQLite database is not accepted as a consistent backup unless performed through a documented SQLite-safe mechanism and validated. The key must never be embedded in the backup or installer.

## 6. Compatibility policy

- New client versions must negotiate LAN protocol and server capability before any mutation.
- Host schema compatibility is determined by the host binary; clients do not infer schema version from a local copy.
- During a staged rollout, document the allowed host/client version matrix. Reject unsupported clients with a clear upgrade instruction.
- Rollback of the application binary is permitted only if the older binary explicitly supports the current schema. Otherwise restore the matching pre-upgrade backup under the controlled recovery process.
- Installer uninstall/repair must preserve user data and backups by default.

## 7. Evidence required per migration

- Reviewed migration specification and checksum.
- Source/target schema version and compatibility matrix.
- Synthetic fixtures covering empty, typical, large, malformed, and edge-case data.
- Upgrade tests from every supported prior schema version.
- Interrupted-process tests at each durable step.
- Concurrent-process exclusion test.
- Integrity, FK, row-count, ledger-total, and domain-invariant checks.
- Backup/restore test and measured duration.
- Windows 10/11 and supported Linux release test evidence.
- Signed release provenance tied to the exact source commit.

## 8. Explicit non-goals

No automatic downgrade, no silent key replacement, no peer database migration by LAN clients, no unverified file-level rollback, and no live-user database experimentation.

## 9. Approval gate

The exact migration set and its execution are blocked until the final schema and policy decisions are approved and the user separately authorizes migration implementation. This document itself does not grant that authorization.
