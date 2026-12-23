# V1.0 Deployment and Recovery Runbook

Status: proposed operational runbook. Exact UI paths and commands will be added after implementation. This document does not authorize access to a user's live database.

## Deployment modes

### Standalone
- Install on one supported Windows 10/11 or documented Linux computer.
- Keep DB and key material on that computer under protected app storage and OS credential store.
- Normal operation must work with networking disabled.
- Never place the live SQLite DB on SMB/NFS or network/removable shares.

### LAN host/client
- One designated host owns backend, encrypted DB, keyring entry, backups, and authoritative clock.
- Clients connect to host API; they receive neither DB files nor encryption keys and never write independently.
- LAN listener is enabled only by explicit host setup; default remains standalone and closed to inbound connections.
- Restrict firewall rules to the shop network and intended clients.
- Pair/revoke clients through authenticated administration.

## Pre-deployment
- Verify OS support, disk space, installer signature, and published SHA-256.
- Confirm backup destination capacity and access.
- Complete protected first-run Super Admin setup.
- For LAN, document host identity, address strategy, pairing, and recovery contact.
- Record app version, release SHA, OS build, and installation time.

## Routine operations
- Keep OS security protections enabled and apply supported updates.
- Review last verified backup, not merely last backup creation time.
- Monitor disk space and health diagnostics.
- Review privileged role changes, failed authentication, exports, refunds, stock adjustments, and restore attempts.
- Re-test scanners/printers after driver or OS changes.
- Do not copy an open live DB as a substitute for supported backup.

## Host unavailable
1. Clients display host unavailable and stop authoritative mutations.
2. Do not create a second host or open the DB from a client.
3. Restore host service/connectivity and verify DB health.
4. Retry ambiguous operations only with their original idempotency key.
5. Reconcile pending sales/payments/repairs before normal work resumes.

## Backup and restore
- Periodically verify backup integrity and recovery credentials in a disposable environment.
- Before restore, stop new work and acquire exclusive maintenance lock.
- Restore to staging; verify archive, DB integrity, schema compatibility, and encryption protection.
- Activate only after all checks pass; retain previous active DB until post-restore verification.
- Never overwrite/delete the only known-good backup during restore.
- Record actor, reason, backup identity, verification, and outcome in audit evidence.
- Failed verification blocks activation.

## Incident response
- Isolate a suspected compromised host from LAN without deleting evidence.
- Preserve logs and exact build identifiers; do not include secrets in incident reports.
- Revoke compromised client credentials/certificates where applicable.
- Do not perform ad-hoc SQL repairs on production data.
- Restore only from a verified backup through documented recovery.
- Escalate suspected key compromise, corruption, or unauthorized financial changes for specialist review.

## Recovery drill
Use synthetic data to rehearse host loss, backup discovery, restore verification, key availability, client reconnection, and operation reconciliation. Record duration, failures, recovery point, and recovery time. Do not publish RPO/RTO targets until measured and approved.

This runbook becomes operational only after backup, restore, LAN, signing, and monitoring features are implemented and verified. A preview package is not a production installer.
