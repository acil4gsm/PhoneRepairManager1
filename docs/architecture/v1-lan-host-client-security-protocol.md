# V1.0 LAN Host/Client Security and Connection Protocol

**Status:** Proposed protocol architecture. No listener, network endpoint, firewall rule, certificate, or client enrollment code is created here.

## 1. Deployment topology

- Standalone: local UI and backend services operate against the local encrypted database; no network listener is required.
- LAN: one designated host runs the authoritative backend and encrypted database. Client computers use authenticated application requests over the shop LAN.
- Clients never access the SQLite/SQLCipher file, OS key store, backup directory, or host filesystem directly.
- No peer-to-peer database replication, multi-master writes, or client-side authoritative database.
- Host capacity is established by load tests and supported hardware/network profiles, not an arbitrary fixed client cap.

## 2. Network exposure

- Bind only to an explicitly configured LAN interface/address; default to loopback until host setup is complete.
- Do not bind to all interfaces by default. Reject unexpected interface changes and show the actual reachable address to an administrator.
- Require TLS for all non-loopback traffic. Prefer TLS 1.3, with a carefully reviewed TLS 1.2 fallback only if supported client/platform requirements demand it.
- Disable plaintext fallback, insecure renegotiation, obsolete cipher suites, and certificate-validation bypass.
- Firewall instructions must be narrow: application port only, private shop network only, no router port forwarding or public internet exposure.
- Host discovery may use a local pairing code or administrator-entered address; discovery itself is not authentication.

## 3. Host identity and trust bootstrap

- On first LAN enablement, host creates a private key and certificate identity protected by OS facilities where available.
- Clients must verify the host identity. Use a short-lived one-time pairing code displayed/confirmed on the host to establish trust, then pin the host public-key/certificate identity on that client.
- Certificate renewal must preserve trust through a signed/authorized rotation record or explicit re-pairing. Never silently accept a changed host key.
- Do not reuse the database encryption key as a TLS key or authentication secret.
- Protect private keys from export where platform support permits; document recovery and host replacement.

## 4. Client enrollment and authentication

- Enrollment is an administrator-controlled action tied to a named device and user account; issue a unique client identity and revocable credential.
- User authentication is separate from device enrollment. A valid device must not grant a user business permissions.
- Use short-lived access sessions, refresh rotation, server-side revocation, idle timeout, and replay-resistant request binding.
- Passwords are verified on the host using the approved password-hashing profile; never transmit or store plaintext credentials in logs. Prefer a reviewed challenge/session protocol over custom cryptography.
- Failed authentication and pairing attempts are audited and rate-limited. Do not impose an automatic permanent lockout that enables denial of service; use bounded delays and administrator visibility.
- Device removal revokes all credentials and sessions associated with that client.
- Role and permission checks are enforced by the host on every protected operation, never trusted from the client UI.

## 5. Request protocol

Each request carries:
- protocol major/minor version;
- request ID and correlation ID;
- authenticated session/device context;
- operation name and typed payload;
- idempotency key for retryable mutations;
- client build identifier.

Host response carries:
- negotiated protocol version;
- correlation/request ID;
- success payload or stable error code;
- authoritative server timestamp;
- retryability classification and optional retry-after hint.

Do not expose SQL, filesystem paths, encryption keys, stack traces, or internal exception strings.

## 6. Consistency and retry

- Host is the sole authority for timestamps, stock availability, numbering, pricing rules, permissions, and transaction outcome.
- Mutations are transactional and idempotent. Reuse of an idempotency key with a different request hash is rejected.
- A client timeout does not imply failure: retry with the same idempotency key to retrieve the original result.
- Clients must not optimistically present a mutation as committed before receiving a host-confirmed outcome. UI may show pending/unknown status.
- Conflicts return current safe state and a stable conflict code; clients refresh before retrying.
- Use bounded request sizes, pagination, server-side filtering, and per-client concurrency limits.

## 7. Availability and host loss

- When host is unavailable, clients enter read-only disconnected state and clearly identify unsaved work.
- No offline queue may silently commit later unless a specific operation has a reviewed conflict/idempotency policy. V1.0 default: no client-side business write queue.
- On reconnect, clients re-authenticate, re-check protocol compatibility and revocation, then refresh authoritative data.
- Host replacement requires verified backup restore, key recovery, host identity rotation/re-pairing, and audit/recovery record.

## 8. Protocol compatibility and versioning

- Host publishes supported protocol range, application build, and capability flags.
- Reject incompatible clients before business mutations.
- Additive optional fields may be compatible within a major version; semantic changes require explicit versioning.
- Contract tests cover oldest supported client against newest host and newest client against oldest supported host.
- Database schema version is never exposed as a client migration instruction.

## 9. Threat controls

Address rogue LAN clients, ARP/DNS spoofing, stolen devices, replay, credential stuffing, host compromise, malicious clients, request flooding, packet capture, certificate substitution, and unauthorized lateral access. TLS protects transport; it does not protect a compromised host or authorize a user.

## 10. Acceptance tests

- LAN traffic is encrypted and host identity validated.
- Wrong/expired pairing code, untrusted certificate, revoked device, revoked user session, and unsupported protocol are rejected.
- Replayed and duplicate mutations do not duplicate sale/payment/stock effects.
- Request hash mismatch for an idempotency key is rejected.
- Client cannot invoke unauthorized commands by bypassing UI.
- Host bind address and firewall exposure are restricted.
- Host loss/recovery and re-pairing are documented and rehearsed.
- Load tests record concurrent clients, throughput, p95/p99 latency, error rate, CPU, memory, DB lock waits, and recovery under network interruption.
