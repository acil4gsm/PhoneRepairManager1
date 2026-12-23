# V1.0 Data Policy Decision Register — Recommended Defaults and Open Approvals

**Status:** Engineering recommendations for review; not approved legal/accounting policy and not executable schema.
**Purpose:** Separate decisions that can safely be standardized as product behavior from decisions requiring business-owner or Algerian professional validation.

## 1. Recommended engineering defaults

| ID | Topic | Recommended V1.0 default | Rationale / guardrail |
|---|---|---|---|
| POL-01 | Money representation | Integer DZD centimes; currency code `DZD`; never floating point. | Deterministic arithmetic and stable historical snapshots. |
| POL-02 | Quantity representation | Integer scaled quantity with immutable per-product scale and base unit; no REAL. | Supports bulk goods without binary floating-point errors. |
| POL-03 | Negative stock | Prohibited by default in every posting path. | Prevents impossible availability and concurrent overselling. |
| POL-04 | Stock authority | Immutable stock movement ledger; balances are transactionally maintained projections and reconcilable. | Reproducibility and auditability. |
| POL-05 | Stock reservation | Reservations reduce available quantity but do not reduce on-hand; expiry/release is explicit. | Separates intention from physical issue. |
| POL-06 | Corrections | Append compensating/reversal records; no destructive edit of posted history. | Preserves financial and inventory provenance. |
| POL-07 | Costing | Moving weighted average for ordinary bulk products; per-unit acquisition cost for serialized high-value devices. | Practical shop valuation; confirm accounting suitability locally. |
| POL-08 | IDs | Opaque stable IDs; human-readable numbers are separate and never primary keys. | Safe references across LAN API and document numbering. |
| POL-09 | Time | Store UTC; configure one explicit shop timezone for display and reporting; use half-open date intervals. | Avoids daylight/time-boundary double counting. |
| POL-10 | Concurrency | Optimistic version checks on mutable records; atomic transaction for every posting. | Prevents stale-screen overwrite and partial posting. |
| POL-11 | Retry safety | Required idempotency key for every externally retryable posting command. | Protects against duplicate checkout/receiving after lost LAN response. |
| POL-12 | Deletion | Archive master data; restrict hard deletion of records referenced by posted history. | Preserves reports and audit trail. |
| POL-13 | Barcode | Barcode resolves a product/serial; scan alone never posts a financial or stock operation. | Prevents accidental transaction. |
| POL-14 | Localization | Persist stable machine keys; translate at presentation time; no translated labels as stored identity. | Consistent multilingual data. |
| POL-15 | Currency display | Arabic `د.ج`; English/French `DA`; persist numeric value and `DZD`, not formatted text. | Locale-safe display. |
| POL-16 | Business week | Saturday start by default; Super Admin configurable. | Matches approved product requirement. |
| POL-17 | Sessions | 30-minute idle expiry, server-side; revoke on account/security changes. | Enforces agreed session policy. |
| POL-18 | LAN topology | Host owns authoritative database; clients use versioned API; no client DB replication. | Single source of truth. |
| POL-19 | SQLite placement | Live DB remains on host local disk, never SMB/NFS share. | Avoids unsafe network filesystem locking semantics. |
| POL-20 | Migration tests | Disposable encrypted databases and released-schema fixtures only. | Protects real user data and key material. |

## 2. Quantity model — proposed precise rule

For each product define:
- one base unit code (piece, meter, gram, etc.);
- one positive integer scale, such as 1 for whole pieces or 1000 for a product measured to thousandths;
- all ledger quantities stored as signed integer multiples of that scale;
- unit conversion table only for explicitly supported conversions, with exact rational conversion factors;
- historical stock movements preserve the unit and scale used at posting.

Do not permit a product's scale or base unit to change after movements exist. If the business needs a different unit, create a controlled conversion/repack operation or a new product identity. Serialized products must move in whole-unit quantities and have one serial identity per physical unit.

Open acceptance test: repeated fractional receipt/issue cycles must reconcile exactly to the smallest supported quantity with no floating-point drift.

## 3. Money and rounding model — proposed engineering rule

- Store DZD amounts as integer centimes.
- Each calculation must state its rounding boundary: unit price, line extension, discount, tax and document total.
- Never silently convert a displayed rounded amount back into a stored source amount.
- Store the exact rate/discount basis and calculation version used on issued documents.
- Unit prices may need a finer internal precision than one centime for percentage discounts or weighted cost; if so, use rational numerator/denominator or a documented high-precision integer scale, then round only at the approved legal/business boundary. Do not improvise this during UI implementation.
- Tax codes/rates are configuration with effective dates and audit history; no tax rate is assumed by this document.

**Pending professional validation:** Algerian tax treatment, mandatory invoice fields, rounding rules, numbering series and retention requirements. Do not market the application as legally compliant until validated against current applicable requirements.

## 4. Stock and valuation — proposed engineering rule

- Default negative stock is denied, including repairs, sales, supplier returns and stock adjustments.
- A stock adjustment requires permission, reason and audit event. A threshold-based second approval may be configured.
- Reservation expiry must release reserved quantity through a recorded event; do not silently delete an expired reservation.
- Return intake is not automatically sellable stock. Record condition and disposition before adding available quantity.
- Moving weighted average is a candidate for ordinary inventory. Serialized devices retain per-unit acquisition cost and serial identity.
- Define treatment for freight, supplier discounts, supplier returns, write-offs, damaged goods and cost corrections before financial reporting.

## 5. Numbering and issued documents

Recommended engineering invariants:
- Number allocation and document issue happen in one database transaction.
- An issued number is never reused, including after void.
- Reprints use the original immutable snapshot and are distinguishable as copies/reprints where required.
- Document type series are separate (receipt, invoice, credit note, repair estimate/receipt).
- Sequence state is protected against concurrent allocation by multiple LAN clients.

**Pending professional validation:** whether gaps are permitted, series reset/effective-date rules, required document categories, and legal retention/formatting. Until validated, do not claim legal invoice compliance.

## 6. Customer privacy and retention

Recommended defaults:
- Collect only fields needed to complete the sale/repair and contact the customer.
- IMEI/serial is optional unless required for the specific device workflow; mask it in ordinary lists and restrict reveal/search.
- Never collect device unlock PIN/password in ordinary notes. If a repair procedure truly requires temporary credentials, define a separate secure one-time process with explicit consent, expiry and deletion.
- Provide archive/anonymization workflow only after retention and accounting obligations are confirmed.
- Customer contact search should avoid broad plaintext indexing of protected values; choose a keyed search-token strategy only after key rotation and recovery design.
- Attachments are allowlisted, size-limited, malware-screened where supported, stored under opaque object IDs and backed up under a defined retention policy.

## 7. Audit and idempotency

Recommended idempotency behavior:
1. Client creates a cryptographically random key per user-intended posting action.
2. Host scopes it by client identity, actor, operation and key.
3. Host stores canonical request hash and final outcome in the same transaction as the posting.
4. Same key and same hash returns the original outcome.
5. Same key and different hash returns a conflict and is logged.
6. Client must not generate a new key just because a response timed out; retry the original action with the same key.

Recommended audit integrity:
- Append-only event records with monotonic sequence and canonical serialization.
- Hash chaining can detect alteration/deletion but does not by itself prevent a privileged attacker from rewriting the whole chain. Define external/OS-protected anchor strategy and signing-key custody before claiming tamper-proof audit.
- Audit redaction is allowlist-based. Never store passwords, hashes, tokens, database keys, recovery secrets, card credentials or unnecessary IMEI/serial.
- Audit export requires a dedicated permission and produces a verifiable manifest.

## 8. Remaining owner/professional decisions

These should remain open until confirmed rather than being invented by engineering:
- Exact product units and whether fractional sales are needed for any category.
- Whether weighted-average costing is suitable for the shop's accounting practice.
- Algerian tax rates, tax-inclusive/exclusive behavior and invoice legal requirements.
- Document series numbering, gaps, resets and mandatory document types.
- Customer/device retention periods and anonymization obligations.
- Number of cash drawers/terminals and whether a cash session belongs to employee, terminal or drawer.
- Whether multiple stock locations/bins are needed in the first release.
- Attachment types, retention and malware scanning requirements.
- LAN certificate enrollment/rotation and host-replacement recovery.
- Audit retention, external anchor and signing-key custody.

## 9. Implementation gate

This register does not authorize DDL or migrations. Before schema implementation:
1. Product owner reviews engineering defaults.
2. Professional accounting/legal items are validated locally.
3. Decisions are reflected in the data dictionary and workflow specifications.
4. Final entity/column/constraint catalogue is versioned and approved.
5. Separate explicit approval is obtained for migration implementation.
6. Migrations are tested only on disposable encrypted databases with backup/restore recovery tests.
