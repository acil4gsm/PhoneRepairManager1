# POS Sales, Payments and Refunds — V1.0 Design

**Status:** Design only. No executable SQL or implementation is included.

## Sale lifecycle
Draft/cart is editable and has no stock or financial posting. Pending payment may reserve stock only if reservation expiry and release rules exist. Posted sale commits immutable line snapshots, stock movements, payment allocations, receipt number and audit event atomically. A posted sale is never deleted. Voids and refunds create reversal records.

## POS interaction
Support barcode/QR, SKU, name and optional serial/IMEI lookup; quantity, unit, price override, discount, customer selection, repair-ticket linkage and hold/resume cart. Clearly distinguish draft from posted. Scanning alone must never post a sale. Support keyboard-first and touch-friendly use.

## Pricing and totals
Each line snapshots product description, SKU, unit, unit price, discount, tax treatment and rounding basis. Catalog edits cannot alter historical sales. Use integer DZD minor units, never floating-point money. Tax applicability and inclusive/exclusive behavior must be defined before implementation; do not assume a rate. Price/discount overrides require permission and audit.

## Payments
Represent tenders as typed methods (cash, bank/card terminal, transfer, other configured tender) without storing PAN, CVV, PIN or online banking credentials. Support split tender. Each payment records amount, currency, method, reference where applicable, status and actor. Payment allocation explicitly links tender to documents.

Cash received, change due and allocated amount are distinct. Change cannot exceed cash tender. Unallocated customer credit is an explicit balance/liability, not silently revenue.

## Refunds and reversals
Refunds are separate records with reason, actor, approval where required, destination tender and line-level quantities/amounts. Refund quantity/value cannot exceed refundable remainder. Return-to-stock is separate: only inspected/resalable goods create an inbound movement. Damaged goods are quarantined or disposed. A locally recorded transfer is not proof an external transfer settled.

## Cash sessions
Opening records employee, terminal, float and time. Movements capture paid-in/out reason and actor. Closing computes expected cash from posted cash tenders, refunds and movements; employee records counted cash and variance. Reopening requires permission and an audit event.

## Atomic posting and idempotency
One transaction posts sale header, immutable line snapshots, stock movements, payment allocations, document number, cash-session effect and audit event. Validate stock, discount authority, open cash session and expected version inside the transaction. Same idempotency key with a different request hash is rejected.

## Acceptance tests
Concurrent checkout for last unit; duplicate post after lost response; split payment/change; refund cap; partial refund; void with stock reversal; return inspection; cash variance; stale price override; and receipt reproduction after catalog edits.
