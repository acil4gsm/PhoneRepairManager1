import test from 'node:test'
import assert from 'node:assert/strict'

import { getPageTitleTranslationKey, pageTitleTranslationKeys } from '../src/app/config/pageMetadata.ts'
import { supportedLanguages, translate } from '../src/app/i18n/index.ts'

const expectedPages = [
  'Dashboard',
  'Repair Orders',
  'Customers',
  'Devices',
  'Employees',
  'Inventory',
  'Suppliers',
  'Invoices',
  'Expenses',
  'Reports',
  'Settings',
  'Audit Log',
]

test('all twelve application pages have a unique title translation mapping', () => {
  const mappedPages = Object.keys(pageTitleTranslationKeys)

  assert.deepEqual([...mappedPages].sort(), [...expectedPages].sort())
  assert.equal(new Set(mappedPages).size, expectedPages.length)
})

test('every page title resolves to non-empty text in all supported languages', () => {
  for (const page of expectedPages) {
    const key = getPageTitleTranslationKey(page)

    for (const language of supportedLanguages) {
      const title = translate(language, key)
      assert.equal(typeof title, 'string', `${page} (${language})`)
      assert.ok(title.trim().length > 0, `${page} (${language})`)
    }
  }
})

test('page title lookup preserves the canonical mapping', () => {
  for (const [page, key] of Object.entries(pageTitleTranslationKeys)) {
    assert.equal(getPageTitleTranslationKey(page), key)
  }
})
