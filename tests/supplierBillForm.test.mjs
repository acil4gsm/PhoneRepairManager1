import test from 'node:test'
import assert from 'node:assert/strict'

import { calculateSupplierBillReceiptLineTotal, calculateSupplierBillReceiptSelection } from '../src/features/finance/supplierBillForm.ts'

const receiptLines = [
  {
    purchase_receipt_line_id: 'receipt-line-a',
    receipt_number: 'GR-001',
    purchase_order_line_id: 'po-line-a',
    sku_snapshot: 'SCREEN-A',
    name_snapshot: 'Replacement screen',
    received_quantity: 5,
    invoiced_quantity: 1,
    returned_quantity: 0,
    remaining_quantity: 4,
    unit_cost_minor: 500,
  },
  {
    purchase_receipt_line_id: 'receipt-line-b',
    receipt_number: 'GR-002',
    purchase_order_line_id: 'po-line-b',
    sku_snapshot: 'BATTERY-B',
    name_snapshot: 'Battery',
    received_quantity: 3,
    invoiced_quantity: 0,
    returned_quantity: 0,
    remaining_quantity: 3,
    unit_cost_minor: 125,
  },
]

test('calculates exact receipt-backed invoice lines and total', () => {
  assert.deepEqual(
    calculateSupplierBillReceiptSelection(receiptLines, {
      'receipt-line-a': '2',
      'receipt-line-b': '1',
    }),
    {
      lines: [
        { purchase_receipt_line_id: 'receipt-line-a', invoiced_quantity: 2 },
        { purchase_receipt_line_id: 'receipt-line-b', invoiced_quantity: 1 },
      ],
      totalMinor: 1125,
    },
  )
})

test('ignores blank and zero quantities without creating invoice lines', () => {
  assert.deepEqual(
    calculateSupplierBillReceiptSelection(receiptLines, {
      'receipt-line-a': '',
      'receipt-line-b': '0',
    }),
    { lines: [], totalMinor: 0 },
  )
})

test('rejects fractional, negative, nonnumeric, and over-remaining quantities', () => {
  for (const value of ['1.5', '-1', 'abc', '5', '1e2']) {
    assert.equal(
      calculateSupplierBillReceiptSelection(receiptLines, { 'receipt-line-a': value }),
      null,
      `expected invalid quantity ${value} to be rejected`,
    )
  }
})

test('rejects unsafe products and totals rather than displaying rounded currency', () => {
  const unsafeLine = { ...receiptLines[0], unit_cost_minor: Number.MAX_SAFE_INTEGER }
  assert.equal(
    calculateSupplierBillReceiptSelection([unsafeLine], { 'receipt-line-a': '2' }),
    null,
  )
  assert.equal(
    calculateSupplierBillReceiptSelection(
      [unsafeLine, { ...unsafeLine, purchase_receipt_line_id: 'receipt-line-c' }],
      { 'receipt-line-a': '1', 'receipt-line-c': '1' },
    ),
    null,
  )
})

test('rejects duplicate receipt source IDs and invalid source unit costs', () => {
  assert.equal(
    calculateSupplierBillReceiptSelection([receiptLines[0], receiptLines[0]], { 'receipt-line-a': '1' }),
    null,
  )
  for (const unitCost of [0, -1, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
    assert.equal(
      calculateSupplierBillReceiptSelection(
        [{ ...receiptLines[0], unit_cost_minor: unitCost }],
        { 'receipt-line-a': '1' },
      ),
      null,
    )
  }
})

test('rejects malformed remaining and returned quantities', () => {
  for (const remaining of [-1, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
    assert.equal(
      calculateSupplierBillReceiptSelection(
        [{ ...receiptLines[0], remaining_quantity: remaining }],
        { 'receipt-line-a': '1' },
      ),
      null,
    )
  }
  for (const returned of [-1, 1.5, Number.MAX_SAFE_INTEGER + 1, 5]) {
    assert.equal(
      calculateSupplierBillReceiptSelection(
        [{ ...receiptLines[0], returned_quantity: returned }],
        { 'receipt-line-a': '1' },
      ),
      null,
    )
  }
  assert.equal(
    calculateSupplierBillReceiptSelection(
      [{ ...receiptLines[0], returned_quantity: 2, remaining_quantity: 2 }],
      { 'receipt-line-a': '3' },
    ),
    null,
  )
})


test('calculates each displayed line total safely', () => {
  assert.equal(calculateSupplierBillReceiptLineTotal(receiptLines[0], '3'), 1500)
  assert.equal(calculateSupplierBillReceiptLineTotal(receiptLines[0], ''), 0)
  assert.equal(calculateSupplierBillReceiptLineTotal(receiptLines[0], '5'), null)
  assert.equal(calculateSupplierBillReceiptLineTotal(receiptLines[0], '1.5'), null)
  assert.equal(calculateSupplierBillReceiptLineTotal({ ...receiptLines[0], remaining_quantity: Number.NaN }, '1'), null)
  assert.equal(calculateSupplierBillReceiptLineTotal({ ...receiptLines[0], invoiced_quantity: 4 }, '1'), null)
  assert.equal(
    calculateSupplierBillReceiptLineTotal(
      { ...receiptLines[0], unit_cost_minor: Number.MAX_SAFE_INTEGER },
      '2',
    ),
    null,
  )
})
