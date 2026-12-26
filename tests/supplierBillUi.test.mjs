import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'

const ui = await readFile(new URL('../src/features/finance/FinanceWorkspace.tsx', import.meta.url), 'utf8')
const formLogic = await readFile(new URL('../src/features/finance/supplierBillForm.ts', import.meta.url), 'utf8')

test('supplier bill UI loads receipt lines and ignores stale purchase-order responses', () => {
  assert.match(ui, /list_supplier_billable_receipt_lines/)
  assert.match(ui, /const requestId = \+\+billReceiptRequestId\.current/)
  assert.match(ui, /requestId === billReceiptRequestId\.current/)
  assert.match(ui, /setBillReceiptLinesLoading\(true\)/)
  assert.match(ui, /setBillReceiptLinesLoading\(false\)/)
})

test('supplier bill UI exposes loading, empty, and failure states', () => {
  assert.match(ui, /finance\.receiptLinesLoading/)
  assert.match(ui, /finance\.noBillableReceiptLines/)
  assert.match(ui, /finance\.receiptLinesLoadFailed/)
  assert.match(ui, /finance\.refreshReceiptLines/)
  assert.match(ui, /billReceiptLinesError/)
  assert.match(ui, /role="alert"/)
  assert.match(ui, /role="status"/)
})

test('receipt-linked invoice quantities and totals are accessible and guarded', () => {
  assert.match(ui, /finance\.invoiceQuantity/)
  assert.match(ui, /finance\.receivedQuantity/)
  assert.match(ui, /finance\.alreadyInvoiced/)
  assert.match(ui, /finance\.returnedQuantity/)
  assert.match(ui, /finance\.remaining/)
  assert.match(formLogic, /line\.returned_quantity/)
  assert.match(formLogic, /received_quantity - line\.invoiced_quantity - line\.returned_quantity/)
  assert.match(ui, /calculateSupplierBillReceiptLineTotal/)
  assert.match(ui, /calculateSupplierBillReceiptSelection/)
  assert.match(ui, /readOnly=\{Boolean\(billPurchaseOrderId\)\}/)
  assert.match(ui, /formatMinorUnits\(billReceiptTotal\)/)
  assert.doesNotMatch(ui, /purchaseOrderLimitNote/)
  assert.match(ui, /lines: billPurchaseOrderId \? selectedLines : null/)
  assert.match(ui, /billReceiptLinesLoading \|\|/)
  assert.match(formLogic, /Number\.isSafeInteger\(totalMinor\)/)
  assert.match(formLogic, /quantity > line\.remaining_quantity/)
})

test('legacy standalone supplier bills keep their manually entered amount path', () => {
  assert.match(ui, /billPurchaseOrderId \? billReceiptSelection\?\.totalMinor \?\? null : parseMinorUnits\(billAmount\)/)
  assert.match(ui, /purchase_order_id: billPurchaseOrderId \|\| null/)
})
