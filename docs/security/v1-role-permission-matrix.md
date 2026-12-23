# V1.0 Role and Permission Matrix

Status: proposed authorization baseline; approval is required before implementation. No roles, permission records, or migrations are created by this document.

## Security invariants
- Deny by default. Every backend operation checks explicit permission; hiding a menu is UX only.
- In LAN mode the host is authoritative for identity, permissions, and business mutations. Client-supplied role claims are never trusted.
- One Super Admin is provisioned during first run and cannot be removed, disabled, demoted, or orphaned through ordinary administration.
- Users may hold multiple roles. Effective grants are combined, while high-risk actions use separate approval gates.
- Direct Admin grants/revocations are audited with actor, target, role/permission, reason, timestamp, and outcome.
- Idle session timeout is 30 minutes. Failed authentication attempts are logged; this baseline does not impose automatic account lockout.
- Passwords use Argon2id. Restore must re-establish current encryption protection before restored data is opened.

## Proposed roles
| Role | Intended scope |
|---|---|
| Super Admin | Protected system authority and recovery |
| Shop Admin | Shop configuration and broad operational administration |
| Manager | Daily operations, approvals, controlled adjustments, reports |
| Cashier | POS checkout, receipts, customer lookup, own cash session |
| Technician | Assigned repair jobs, diagnosis, parts requests/consumption under policy |
| Inventory Clerk | Catalogue maintenance, receiving, counts, stock operations within policy |
| Accountant / Reports Viewer | Financial views, reconciliation, approved exports; no operational mutation by default |

These are proposed role profiles, not a frozen catalogue.

## Permission matrix
Legend: A administer; C create; R read; U update; P post/commit; Ap approve; X export; — no grant by default.

| Capability | Super Admin | Shop Admin | Manager | Cashier | Technician | Inventory Clerk | Accountant / Viewer |
|---|---:|---:|---:|---:|---:|---:|---:|
| Operational dashboard | R | R | R | scoped R | scoped R | scoped R | R |
| Users and ordinary roles | A | A | — | — | — | — | — |
| System/security settings | A | A | limited | — | — | — | — |
| Customer records | R | R | R | scoped R | scoped R | — | limited R |
| Create/update customers | C/U | C/U | C/U | C/U | limited U | — | — |
| Create repair job | C | C | C | C | — | — | — |
| Update assigned repair | U | U | U | limited U | scoped U | — | — |
| Change repair status / complete | P | P | P/Ap | — | scoped P | — | — |
| Approve quote / discount exception | — | Ap | Ap | — | — | — | — |
| View inventory | R | R | R | lookup R | availability R | R | R |
| Maintain product catalogue | A | A | U | — | — | C/U | — |
| Receive and post stock | — | A/P | Ap/P | — | — | C/P scoped | — |
| Stock count / adjustment request | — | A/Ap | Ap | — | request | C | — |
| Approve exceptional adjustment | — | Ap | Ap | — | — | — | — |
| POS checkout | — | A | A | C/P scoped | — | — | — |
| Standard discount | — | A | configured limit | configured limit | — | — | — |
| Price override / high discount | — | Ap | Ap | — | — | — | — |
| Record payment | — | A | A | C/P scoped | — | — | — |
| Refund / void / reopen posted sale | — | Ap | Ap within limit | request only | — | — | — |
| Open/close own cash session | — | A | A | C/P own | — | — | — |
| Cash reconciliation / variance approval | — | Ap | Ap | own count only | — | — | R |
| Financial reports | R | R | R | own shift summary | — | stock reports | R |
| Export sensitive data | A/X | controlled X | limited X | — | — | limited X | approved X |
| Audit log | R | R | limited R | — | — | — | limited R |
| Backup / verify backup | A | A | request | — | — | — | — |
| Restore active database | A with re-auth | request | — | — | — | — | — |
| Encryption/key lifecycle | A protected flow | — | — | — | — | — | — |

## Mandatory authorization rules
1. Scope queries by permitted shop context and, where applicable, assigned jobs, cash session, and shift.
2. Re-check permission inside the transaction immediately before financial or inventory posting.
3. Require step-up re-authentication for restore, key-sensitive actions, privilege escalation, and configured critical actions.
4. Separate request and approval for exceptional discounts, stock adjustments, refunds, cash variances, and restore.
5. Prevent self-approval for configured high-risk operations.
6. Audit denied sensitive attempts and successful changes. Never log passwords, keys, tokens, or full payment credentials.
7. Treat export as a separate permission; scope and audit it.
8. Apply role changes at the next authorization check and revoke stale sessions/tokens where practical.
9. Enforce Super Admin protection in backend invariants, not only UI controls.
10. A route or page never implies permission.

## Decisions required
- Confirm final roles and whether profiles are editable templates.
- Set numeric discount, refund, and adjustment thresholds.
- Decide visibility of customer contact data and financial reports.
- Decide whether technicians may consume parts directly or only request them.
- Define step-up re-authentication duration and Super Admin credential recovery.
- Decide approval requirements for exports.

## Acceptance tests
- Direct API/command calls cannot bypass authorization.
- Multi-role union and role revocation behave correctly.
- Ordinary admins cannot disable, demote, delete, or replace Super Admin.
- Self-approval is rejected where separation is required.
- Denied and successful sensitive actions create safe attributable audit events.
- Idle timeout and failed-login logging work without automatic lockout.
- LAN clients cannot forge host-side role state.
