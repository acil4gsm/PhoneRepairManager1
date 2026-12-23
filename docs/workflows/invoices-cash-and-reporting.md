# Invoices, Cash Control and Reporting — V1.0 Design

**Status:** Design proposal only.

## Issued documents
Define document types and numbering series independently (sales receipt, invoice, repair estimate, repair receipt, credit note). Each series has prefix/configuration, effective date, sequence and status. Allocate numbers in the same transaction as posting. Issued numbers are never reused, including after void.

Store immutable document snapshots: shop identity, necessary customer details, line descriptions, quantities, unit prices, discounts, tax treatment, totals, currency, issue time, number and source references. Later edits to shop profile/catalog cannot change old documents. Reprints reproduce the issued snapshot and are marked as copies where policy requires.

## Financial precision
Store money as integer DZD minor units with explicit currency. Display formatting is locale-only: Arabic uses د.ج; English/French use DA. Define rounding at line/document level, discount order, tax rounding and change before implementation. Do not invent tax rates or legal invoice fields; validate Algerian requirements with qualified local accounting/legal review.

## Cash ledger
Cash activity includes opening float, cash sale tender, cash refund, paid-in/out, transfer and close variance. Every movement references source and actor. Expected drawer cash is computed from posted movements, not an editable total. Bank/card/transfer tenders are separate from physical cash.

## Reporting definitions
Each KPI needs a written definition and source:
- Gross sales: posted sale line totals before refunds, with defined discount/tax basis.
- Net sales: posted sales less posted refunds/void reversals under defined treatment.
- Cash received: cash tender movements, not total sales.
- Outstanding balance: posted receivable less allocations/credits.
- Repair revenue: distinguish labor/service revenue from parts revenue.
- Inventory valuation: selected costing method and stock disposition rules.
- Margin: net revenue less recognized cost, with explicit exclusions.

Draft, posted, voided and refunded values must be separately filterable. Respect timezone and week-start configuration (Saturday default, Super Admin configurable). Use half-open date intervals to avoid boundary double counting.

## Closing and reconciliation
Daily close is a read-only snapshot of tender totals, expected/counted cash/variance, refunds, voids, stock adjustments and exceptions. Reconciliation never silently alters transactions; corrections are separately posted and audited.

## Acceptance tests
Concurrent document numbering, rollback before commit, reprint immutability, refund impact, cash/non-cash separation, Saturday/Friday boundary, timezone changes and reproducible reconciliation.
