# V1.0 Threat Model and Security Verification Plan

Status: initial threat model requiring engineering and owner review. It is not a security certification.

## Assets
Encrypted database and backups; database key and backup recovery credentials; employee credentials, sessions, roles and Super Admin; customer contact data, device identifiers, repair notes and attachments; sales, payments, refunds, cash, stock and issued documents; audit/anchor material; release artifacts and update channel.

## Trust boundaries
1. Desktop process ↔ OS, filesystem, keyring, user account.
2. Frontend ↔ Tauri command boundary.
3. LAN client ↔ authoritative host API.
4. Host process ↔ encrypted DB and attachment storage.
5. Backup file ↔ restore workflow.
6. Build/release pipeline ↔ signed installer/update distribution.

## Threats and controls
| Threat | Potential impact | Required control | Verification |
|---|---|---|---|
| Database copied | Business data disclosure | SQLCipher, OS-protected key, restrictive permissions | Offline copy/wrong-key tests |
| Keyring missing/replaced | Data loss or unsafe re-key | Fail closed; never silently replace key for existing DB | Missing-key regression |
| UI permission bypass | Unauthorized refund/export | Backend authorization on every command | Direct low-privilege invocation |
| LAN client impersonation | Unauthorized access/mutation | Authenticated pairing, TLS, revocation, host authorization | Certificate/revocation tests |
| Replay/duplicate request | Duplicate sale/payment/stock | Idempotency bound to request content and actor | Replay/altered-payload tests |
| Concurrent process opens DB | Unsafe ownership/maintenance | Cross-process lock and SQLite safeguards | Two-process/crash test |
| Malicious attachment/path | Arbitrary file access/exfiltration | Server-generated IDs, path confinement, validation, size/type limits | Traversal/malformed-file tests |
| Backup substitution/tampering | Unsafe restore | Authenticated integrity metadata and verify-before-activate | Bit-flip/truncation/substitution |
| Audit tampering | Concealed privileged action | Append-only semantics plus cryptographic chain/anchor | Modify/delete/reorder tests |
| Secret leakage in logs | Credential/key disclosure | Structured redaction and automated scans | Log scanning |
| Dependency/build compromise | Malicious release | Lockfiles, review, SBOM, signed provenance, protected CI | Pipeline verification |
| Installer spoofing | Altered binary installation | Signing, timestamp, hash/provenance | Signature/hash checks |
| Host outage/partition | Lost or duplicated operations | No client authority; outcome-unknown and idempotent retry | Partition/restart tests |
| Weak recovery | Account takeover or permanent lockout | Documented recovery without bypassing encryption | Recovery drill |

## Security requirements
- Keep DB keys and keyring APIs exclusively in host process; never send them to UI or clients.
- Never expose arbitrary SQL, shell execution, raw paths, or generic file reads through commands/API.
- Validate inputs at transport and domain boundaries; use parameterized SQL.
- Enforce least privilege and separate approval for high-risk actions.
- Re-authenticate for restore, key lifecycle, privilege escalation, and critical settings.
- Use TLS with authenticated host identity; define pairing, rotation, revocation, and recovery.
- Redact PII, passwords, tokens, key material, and payment credentials from logs/crash reports.
- Apply abuse controls without contradicting the no-automatic-account-lockout policy.
- Verify signatures for release/update channels where supported.

## Verification gates
- Threat model reviewed against actual commands and data flows.
- Every endpoint has authorization mapping and input-validation tests.
- No plaintext secrets in DB, logs, backups, crash reports, or client packages.
- Key loss never silently creates a replacement for an existing DB.
- LAN authentication, revocation, TLS, replay, and host-only DB access tests pass.
- Audit verification detects tampering; anchor rotation is documented.
- SBOM/provenance generated for exact release SHA.
- Independent review of cryptography and recovery flows before release.

Residual risks include physical compromise of an unlocked computer, OS administrator compromise, ransomware, stolen recovery credentials, insider collusion, and LAN compromise. Document mitigations; do not claim absolute protection.
