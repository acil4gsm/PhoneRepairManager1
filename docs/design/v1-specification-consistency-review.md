# V1.0 Specification Consistency and Open-Conflict Review

Status: cross-document design review; recommendations are not implementation authorization. Reviewed against architecture/service boundaries, workflows, logical relationships, UX/localization review, column dictionary, and data policy register.

## Consistent baseline
- Standalone mode is one fully offline computer.
- LAN mode uses one designated host with the authoritative backend/database; clients are not peer database replicas.
- No multi-branch scope in V1.0.
- English, Arabic RTL, and French; locale-aware DZD display.
- Default business week Saturday–Friday, configurable by Super Admin.
- Financial and inventory operations require transactional posting, idempotency, and auditability.
- Repair, POS, purchasing, inventory, cash, and reporting share authoritative business records.
- Encrypted SQLite/SQLCipher remains the baseline. No migration is authorized here.

## Conflicts and open decisions
| Topic | Risk / ambiguity | Recommendation | Owner decision |
|---|---|---|---|
| DZD precision and rounding | Integer minor units may imply centimes while operational prices display DA | Define canonical stored unit, precision, rounding mode, and display conversion once | Yes; accounting review |
| Taxes and invoice compliance | Tax rates, invoice fields, exemptions, retention may be regulated | Keep tax configuration unset until reviewed against current Algerian requirements; do not invent rates or claim compliance | Yes; qualified local review |
| Quantity scale | Scaled integers may conflict with unit-only products and fractional consumables | Define per-unit precision and enforce product-specific scale | Yes |
| Negative stock | Backorders and repair reservations may differ from on-hand stock | Default deny negative available stock; model reservations separately | Confirm |
| Costing | Weighted average and serial-specific cost differ | Moving weighted average for ordinary stock; item-specific acquisition cost for serialized devices | Confirm accounting policy |
| Inventory locations | One shop may still need shelves, repair bench, quarantine | Include internal locations only if needed; do not imply branches | Confirm minimum |
| Serial uniqueness | IMEI/serial may duplicate across categories or suppliers | Define normalized identifier type and uniqueness scope; support multiple identifiers if justified | Yes |
| Cash session ownership | Shared till vs cashier-owned session changes close rules | Make till/session ownership explicit; define handover and manager override | Yes |
| Document numbering | Counter scope, annual reset, gaps, cancellations unclear | Host-generated transactional numbers; never reuse issued numbers; define prefix/period | Yes |
| Customer privacy | PII across repairs, sales, exports, backups needs lifecycle rules | Minimize fields, scope access, audit exports, define retention/deletion/anonymization | Yes |
| Audit integrity | Append-only rows do not prove tamper resistance | Define hash chain/anchor, signing-key custody, rotation, verification; do not equate rows with immutable evidence | Yes; crypto review |
| Cross-process lock | Existing process-local lifecycle gate cannot coordinate multiple app processes | Specify OS/database ownership lock before multi-instance use | Engineering |
| Backup concurrency | Backup/restore may race with writes and cleanup | Shared lifecycle lock, consistent snapshot, verify before atomic activation, protect in-use backups | Engineering |
| LAN trust | Client UI permissions can be forged; host exposed to LAN devices | Host-side authn/authz, pairing, authenticated transport, replay/idempotency protection | Yes |
| Offline authentication | Host availability and recovery differ by deployment mode | Host owns identity state; define break-glass recovery without bypassing encryption | Yes |
| Attachment storage | DB metadata and filesystem blobs complicate encryption and atomic backup | Define encrypted storage, content hashes, staging/finalization, backup inclusion | Engineering |
| Time/business day | UTC timestamps vs local business-day reports | Store UTC instants; derive business dates in configured shop timezone | Confirm timezone |
| Refund/void semantics | Editing posted transactions can corrupt stock/cash history | Posted records immutable; corrections use compensating entries and approval | Confirm roles/thresholds |

## Resolution sequence
1. Freeze money, tax, quantity, serial, and document-number policies before posting workflows.
2. Approve roles, cash-session ownership, discount/refund thresholds, and export scope.
3. Specify LAN authentication/pairing and cross-process DB ownership.
4. Specify attachment encryption and atomic backup inclusion.
5. Review audit-anchor signing and key lifecycle.
6. Only then prepare a schema proposal and migration plan for separate approval.

## Release-blocking ambiguities
Financial workflows are not production-ready while tax/invoice requirements, monetary precision, numbering, refund semantics, and cash reconciliation remain unresolved. LAN mode is not production-ready until host authentication, cross-process locking, retry/idempotency, and host recovery are tested.
