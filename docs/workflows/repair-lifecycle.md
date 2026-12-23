# Repair Lifecycle — V1.0 Design

**Status:** Design only. No schema or runtime behavior is changed.

## Goals
Track a device from intake through diagnosis, customer approval, work, quality checks and handover. Every meaningful transition is attributable, timestamped and auditable. Repair history remains understandable after staff, catalog items or prices change.

## State model
Proposed states: Received; Diagnosing; Awaiting customer approval; Approved; In progress; Waiting for parts; Quality check; Ready for pickup; Delivered; Cancelled. On hold is a reason-coded operational flag, not a replacement for the lifecycle state. Reopening a closed ticket requires elevated permission and creates a history event; it never erases prior closure.

## Intake
Capture unique ticket number, creation time, receiving employee, customer/contact snapshot, device make/model, serial/IMEI only when necessary, visible condition, reported fault, accessories received, estimated completion and customer consent. Prefer not to collect device passcodes; if absolutely required, use a secure one-time procedure outside ordinary notes. Attachments are controlled metadata, not arbitrary client filesystem paths.

Print a receipt with a QR/barcode resolving only to an authorized in-app record. Never encode personal contact details or secrets in the QR payload.

## Diagnosis, quotation and approval
Diagnosis is versioned. Each quote stores line description, labor/parts, quantities, unit prices, discount and validity. Customer approval records who approved, when, method and exact quote revision. A changed scope or price after approval requires a new revision and renewed approval. No silent mutation of an accepted quote.

## Work and inventory effects
Technician assignment is explicit and auditable. Parts may be reserved separately from consumed stock. Posting consumption atomically creates a stock movement linked to the repair. Reversals use compensating movements. Waiting for parts does not consume stock.

## Completion and delivery
Use a configurable, versioned quality checklist and record test outcomes. Ready-for-pickup notification is not proof of delivery. Handover captures recipient, employee, timestamp, condition acknowledgement and payment/credit outcome. Authorized credit exceptions require actor and reason.

## Permissions and invariants
Separate permissions for intake, diagnosis, quote, approve-on-behalf, assign, start work, consume parts, discount, quality sign-off, deliver, cancel, reopen and view sensitive identifiers. Backend enforces every transition.
- Transition commands include expected record version and idempotency key.
- Validate permission, current state, quote revision, stock availability and required fields inside one transaction.
- Every transition writes status history and audit event atomically.
- Duplicate retries return the original outcome.
- Cancellation after consumption requires compensating stock and financial records.
- Delivered tickets are corrected through appended events, not destructive edits.
- Ticket numbers remain unique; issued receipt snapshots are immutable.

## Acceptance tests
Test all allowed/forbidden transitions, stale-version conflicts, duplicate retries, quote revision approval, concurrent stock consumption, cancellation after consumption, unauthorized delivery and audit completeness. Verify Arabic RTL and English/French output.
