# Source snapshot and provenance

Prepared on 2026-12-22 for the private GitHub repository `acil4gsm/PhoneRepairManager1`.

## Source inputs

- Original transfer archive: `PhoneRepairManager-Windows-Transfer-2026-12-19.tar.gz`
- Original archive SHA-256: `0d29a74813074b4f9ae6aea4cbbebfe74baf382261962d8484093ad9ccb97e88`
- The archive was extracted into an isolated workspace. The uploaded archive was preserved unchanged.
- Later source snapshots saved during the 2026-12-22 implementation work were merged for the database lifecycle/shutdown boundary, typed diagnostic command/error contract, page metadata, localization formatting, RTL sidebar behavior, and corresponding Node tests.

## Exclusions

The prepared source omits inherited `.git` metadata (the archive had no commit history), `.security-backups`, manual backup files, generated Tauri schemas, zero-byte inspection artifacts, local databases, database backups, environment files, private-key/keystore file types, logs, installers, PDBs, and build outputs.

## Validation

- Archive listing passed path-traversal checks before extraction.
- Text scan found no matches for the configured private-key, GitHub-token, AWS-key, URL-credential, or generic API-secret patterns. This is a heuristic scan, not a guarantee that arbitrary secrets are absent.
- `git diff --cached --check`: passed on the prepared tree.
- `node --experimental-strip-types --test tests/*.test.mjs`: 20 passed, 0 failed.
- Rust compilation/tests, frontend production build, ESLint, native packaging, and Windows/Linux GUI validation were not run in this environment.

This is a clean source snapshot for version control, not a V1.0 release candidate.
