# V1.0 Service Contracts and Command Boundaries

Status: proposed interface contract. Names and payloads are conceptual; this document adds no Tauri commands, network endpoints, or database tables.

## Boundary model
- React UI calls a narrow application facade; it never issues SQL or decides business invariants.
- Tauri commands are transport adapters: validate input shape, establish trusted caller/session context, invoke application services, and map typed results/errors.
- Application services own use cases and transaction boundaries.
- Domain rules own state transitions, pricing, stock availability, permissions, and invariants.
- Repositories own SQL and persistence mapping; SQLx types do not leak into UI contracts.
- Standalone uses the same application services in-process.
- LAN clients call the host service API. The host executes all authoritative business transactions.
- Database access, encryption keys, and keyring access remain inside the trusted host process.

## Proposed service groups
| Service | Responsibility | Representative operations |
|---|---|---|
| Identity & Access | Authentication, sessions, roles, authorization | sign-in, sign-out, current-session, grant-role, revoke-role |
| Customer | Privacy-scoped customer lookup and profile | create, update, search |
| Repair | Lifecycle, assignment, diagnosis, quotes, status | create-job, assign, revise-quote, approve-quote, complete |
| Catalog & Inventory | Products, serials, stock ledger, counts, receipts | create-product, receive-stock, reserve, release, adjust |
| POS & Sales | Cart validation and sale posting | quote-cart, checkout, get-sale |
| Payments & Refunds | Payment records and compensating refunds | record-payment, request-refund, approve-refund, post-refund |
| Cash Management | Till/session lifecycle and reconciliation | open-session, close-session, reconcile |
| Documents | Number reservation and immutable snapshots | issue-invoice, render-receipt, get-document |
| Reporting & Export | Read models and audited exports | dashboard, sales-report, inventory-report, export |
| Backup & Recovery | Backup verification and restore lifecycle | create, verify, inspect, restore |
| Audit | Security/business evidence and verification | query-audit, verify-chain |

## Request contract
Every mutation should carry:
- Unique request correlation ID.
- Stable idempotency key reused for retries of the same intended operation.
- Expected resource revision where optimistic concurrency applies.
- Actor/session context derived by trusted middleware, never accepted as caller identity.
- Client timestamp only as diagnostic metadata; host assigns authoritative posting time.
- Typed, validated payload.

Host assigns authoritative IDs, posting timestamps, and document numbers. A client may provide an operation UUID but cannot choose the actor or posting sequence.

## Response contract
Return operation/correlation IDs, resulting resource ID and revision, committed/rejected/outcome-unknown status, structured safe error code, retryability classification, and authoritative host timestamp for committed operations.

Never report success before durable commit. If the response is lost after commit, retry with the same idempotency key and recover the original outcome.

## Error taxonomy
- VALIDATION_ERROR: invalid input; change input before retry.
- AUTHENTICATION_REQUIRED: missing or expired session.
- PERMISSION_DENIED: caller lacks permission.
- CONFLICT: stale revision or invalid state transition.
- INSUFFICIENT_STOCK: stock policy prevents posting.
- IDEMPOTENCY_KEY_REUSE: key reused with a different normalized payload.
- HOST_UNAVAILABLE: no authoritative host response; outcome may be unknown after crossing commit boundary.
- MAINTENANCE_LOCKED: backup/restore/maintenance blocks operation.
- INTEGRITY_FAILURE: database/audit/backup verification failure; sensitive writes fail closed.
- INTERNAL_ERROR: unexpected failure with correlation ID and no secret/stack leakage.

## Transaction ownership
- One application-service use case owns one explicit transaction for related business writes.
- Sale posting atomically coordinates sale lines, payment allocations as applicable, inventory movements, cash effects, document snapshot/number, and audit event according to approved policy.
- Repair completion/parts consumption and cash settlement need similarly explicit transaction maps.
- External payment terminals, printing, and filesystem operations do not participate in SQLite transactions; use durable intents/outbox or staged-file patterns where required.
- Never hold a DB transaction while waiting for a user, printer, remote terminal, or long network call.

## LAN security and compatibility
- Authenticate every client to the host and authorize every request on the host.
- Specify pairing, certificate/key rotation, revocation, TLS, and firewall guidance before LAN release.
- Never expose raw SQL, filesystem paths, keyring access, or arbitrary command execution to clients.
- Protect against replay through request binding and idempotency.
- Version the LAN protocol independently. Host advertises supported protocol and minimum client version; incompatible clients are rejected before mutations.
- Migrations are host-owned, backed up, verified, and separately approved. Clients never migrate the authoritative DB.

## Contract acceptance tests
- Direct command/API invocation cannot bypass service authorization.
- Every mutation has documented transaction and idempotency behavior.
- Lost-response retry returns the original committed outcome.
- Host assigns authoritative timestamps and document numbers.
- Unsupported client protocol cannot mutate data.
- No command returns SQL internals, key material, or unredacted secrets.
