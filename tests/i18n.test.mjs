import test from 'node:test'
import assert from 'node:assert/strict'

import {
  formatCurrency,
  formatDate,
  translate,
  supportedLanguages,
  languageMetadata,
} from '../src/app/i18n/index.ts'

test('currency formatting uses the configured DZD label for each language', () => {
  assert.equal(formatCurrency(1250, 'ar'), '1.250 د.ج')
  assert.equal(formatCurrency(1250, 'en'), '1,250 DA')
  assert.equal(formatCurrency(1250, 'fr'), '1 250 DA')
})

test('currency formatting supports decimals and zero without losing precision', () => {
  assert.equal(formatCurrency(1250.5, 'en'), '1,250.5 DA')
  assert.equal(formatCurrency(0, 'ar'), '0 د.ج')
  assert.equal(formatCurrency(1250.567, 'fr'), '1 250,57 DA')
})

test('currency formatting rejects non-finite amounts', () => {
  for (const amount of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
    assert.throws(() => formatCurrency(amount, 'en'), RangeError)
  }
})

test('all supported languages expose the application name translation', () => {
  for (const language of supportedLanguages) {
    assert.equal(typeof translate(language, 'app.name'), 'string')
    assert.ok(translate(language, 'app.name').trim().length > 0)
  }
})

test('date formatting uses the locale configured for each language', () => {
  const date = new Date(2026, 11, 22, 12)

  for (const language of supportedLanguages) {
    const formatted = formatDate(date, language, {
      year: 'numeric',
      month: 'long',
      day: 'numeric',
      timeZone: 'UTC',
    })
    assert.equal(typeof formatted, 'string')
    assert.ok(formatted.length > 0)
  }
})


test('supplier receipt invoice workflow labels are complete in every supported language', () => {
  const keys = [
    'finance.purchaseOrderLineNote',
    'finance.receiptLinesLoading',
    'finance.noBillableReceiptLines',
    'finance.receiptLinesLoadFailed',
    'finance.refreshReceiptLines',
    'finance.receiptNumber',
    'finance.receivedQuantity',
    'finance.alreadyInvoiced',
    'finance.remaining',
    'finance.unitCost',
    'finance.invoiceQuantity',
    'finance.lineTotal',
    'finance.quantityMustBeWithinRemaining',
    'finance.calculatedBillTotal',
    'finance.createSupplierCreditNote',
    'finance.supplierCreditNoteNumber',
    'finance.creditNoteReason',
    'finance.creditNoteLinesLoading',
    'finance.creditNoteLinesFailed',
    'finance.retryCreditNoteLines',
    'finance.noCreditNoteLines',
    'finance.invoicedQuantity',
    'finance.creditedQuantity',
    'finance.remainingCreditQuantity',
    'finance.postSupplierCreditNote',
    'finance.supplierCreditNotes',
    'finance.noSupplierCreditNotes',
    'finance.creditNoteStatus.draft',
    'finance.creditNoteStatus.posted',
    'finance.creditNoteStatus.cancelled',
    'finance.cancelCreditNote',
    'finance.creditNoteInvalidLines',
    'finance.supplierCreditNotePosted',
    'finance.supplierCreditNoteFailed',
    'finance.supplierCreditNoteCancelled',
  ]

  for (const language of supportedLanguages) {
    for (const key of keys) {
      const value = translate(language, key)
      assert.equal(typeof value, 'string', `${language} is missing ${key}`)
      assert.ok(value.trim().length > 0, `${language} has an empty ${key}`)
      assert.notEqual(value, key, `${language} is falling back to the key for ${key}`)
    }
  }
})

test('receipt-line quantity guidance is localized rather than left in English', () => {
  assert.match(translate('ar', 'finance.quantityMustBeWithinRemaining'), /الكمية/)
  assert.match(translate('fr', 'finance.quantityMustBeWithinRemaining'), /quantité/i)
  assert.match(translate('en', 'finance.quantityMustBeWithinRemaining'), /whole-number quantity/i)
})


test('Arabic receipt workflow remains right-to-left while English and French remain left-to-right', () => {
  assert.equal(languageMetadata.ar.direction, 'rtl')
  assert.equal(languageMetadata.en.direction, 'ltr')
  assert.equal(languageMetadata.fr.direction, 'ltr')
})
