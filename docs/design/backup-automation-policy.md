# Automatic Backup Policy

Status: approved implementation policy for MVP/V1.0 backup automation.

## Recovery secret and key handling

- On first enablement, generate a cryptographically random recovery secret with at least 256 bits of entropy. Encode it as a human-copyable recovery code with an explicit checksum or grouping; do not use a human-selected or predictable default.
- Show the recovery code once in a dedicated confirmation flow. Require the operator to acknowledge that it has been stored outside this computer before enabling automatic backups.
- Never persist, log, transmit, or include the plaintext recovery code in diagnostics.
- Derive a master key from the recovery code with Argon2id and a unique, persisted master salt. Store only the derived master key (and non-secret version/salt metadata) in Windows Credential Manager.
- If the credential store is unavailable, the master key is missing, or its version/length is invalid, automatic backup must remain disabled and must report a clear recoverable configuration error. Never fall back to plaintext storage.
- Derive a distinct encryption key for every automatic archive from the master key and a fresh cryptographically random per-archive salt, using a documented domain-separated KDF. Never reuse an archive key or salt.
- The archive format must explicitly identify its KDF/key mode. Preserve read compatibility for existing manual-password archives; do not reinterpret old archives as automatic-key archives.
- Manual backups continue to use their own independent recovery password. They must not silently switch to the automatic recovery key.

## Schedule and execution

- Default schedule: once daily at 02:00 local time.
- Persist the schedule and last successful run in app-owned configuration, not in the business database.
- Calculate the next local occurrence safely across daylight-saving/time-zone changes; do not use a fixed 24-hour sleep as the schedule.
- If the application was closed at the scheduled time, perform at most one catch-up backup after the next successful startup. Do not queue multiple missed daily runs.
- Run backups under the exclusive database maintenance lifecycle permit. Shutdown must wait for an active backup to finish or reach a bounded, safe cancellation point; never terminate midway through publishing an archive.

## Destinations, retry, and publication

- Maintain an internal app-managed backup destination and an optional user-selected external destination.
- Publish only fully written and verified archives. Write to a unique temporary/partial file, flush file contents, verify SQLCipher authentication, integrity and foreign-key constraints, then atomically publish without overwriting an existing archive.
- When the external destination is missing or unavailable, create the scheduled backup in the internal destination and record a retry for the external destination. Retry on later application activity without creating duplicate archives.
- Do not delete an older backup until the replacement archive has been successfully published and independently verified.
- Avoid following untrusted reparse points/symlinks for backup destinations and validate that the destination is writable and not the live database path.

## Retention

- Keep 30 daily, 8 weekly, and 12 monthly recovery points.
- Select weekly and monthly representatives deterministically using local calendar boundaries and persist enough metadata to avoid changing classifications after restart.
- Apply retention only after a successful new backup and a fresh inventory/verification pass.
- Never delete the last known-good backup. Never delete an archive currently being validated or restored.

## Recovery and compatibility

- Restore remains a staged operation; the live database is not replaced until the next startup.
- Verify the complete archive, metadata, schema compatibility, integrity, and foreign keys before staging.
- Preserve the rollback database and pending marker across interruption. A keyring write failure must not destroy the only recoverable copy.
- Automatic archives require the master recovery code when restoring on a different Windows profile/computer. On the original profile, the OS credential store may provide the cached derived master key.
- Existing manual PRMBAK archives remain restorable using their original recovery passwords.

## Required acceptance tests

1. First-enable generation, one-time display/acknowledgement, restart behavior, and proof that plaintext recovery code is absent from files/logs.
2. Credential-store success, unavailable, missing, corrupt, and wrong-length cases; automatic scheduling must fail closed.
3. Per-archive salt/key uniqueness and restore interoperability using the recovery code on a clean test profile.
4. Legacy manual archive compatibility and rejection of wrong recovery codes.
5. Daily schedule at local 02:00, daylight-saving transitions, clock/time-zone changes, and one catch-up after missed runs.
6. Internal-only operation, external destination success, external disconnect/failure fallback, retry without duplicates, and no-overwrite behavior.
7. Retention boundaries for daily/weekly/monthly sets, including protection of the last known-good archive.
8. Process interruption during snapshot, verification, publication, restore staging, restore application, rollback, and credential-store updates.
9. Lifecycle exclusion against concurrent writes and orderly application shutdown.
10. Windows 10 and Windows 11 x64 integration tests using isolated temporary databases and credential-store test identities.

No production database, production credentials, or user backup files may be used by these tests.