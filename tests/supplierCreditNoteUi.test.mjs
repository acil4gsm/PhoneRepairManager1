import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'

const ui = await readFile(new URL('../src/features/finance/FinanceWorkspace.tsx', import.meta.url), 'utf8')
const backend = await readFile(new URL('../src-tauri/src/supplier_credit_notes.rs', import.meta.url), 'utf8')
const migration = await readFile(new URL('../src-tauri/migrations/20261225000500_supplier_credit_note_posting.sql', import.meta.url), 'utf8')
const postingGuards = await readFile(new URL('../src-tauri/migrations/20261225000200_supplier_credit_note_posting_guards.sql', import.meta.url), 'utf8')

test('supplier credit note UI loads exact source bill lines and exposes create/post/cancel lifecycle', () => {
  assert.match(ui, /list_supplier_credit_note_bill_lines/)
  assert.match(ui, /create_supplier_credit_note/)
  assert.match(ui, /post_supplier_credit_note/)
  assert.match(ui, /cancel_supplier_credit_note/)
  assert.match(ui, /supplierCreditNotes\.map/)
  assert.match(ui, /creditLinesLoading/)
  assert.match(ui, /creditLinesError/)
})

test('supplier credit note quantities are bounded by uncredited source invoice quantities', () => {
  assert.match(ui, /max=\{line\.remaining_quantity\}/)
  assert.match(ui, /quantity<=line\.remaining_quantity/)
  assert.match(backend, /supplier_bill_line_id/)
  assert.match(backend, /credited_quantity>invoiced\.saturating_sub\(prior\)/)
  assert.match(postingGuards, /trg_supplier_credit_note_post_validate/)
})

test('supplier credit note posting combines AP, supplier credit and inventory in one transaction', () => {
  assert.match(backend, /SUPPLIER_CREDIT_ACCOUNT/)
  assert.match(backend, /AP_ACCOUNT/)
  assert.match(backend, /INVENTORY_ACCOUNT/)
  assert.match(backend, /post_journal\(/)
  assert.match(backend, /INSERT INTO inventory_movements/)
  assert.match(backend, /supplier_payables\.credit_note\.post/)
  assert.match(migration, /'1300'.*supplier_credits/)
})

test('supplier credit note UI includes retry, empty, validation and translated status states', () => {
  assert.match(ui, /finance\.creditNoteLinesFailed/)
  assert.match(ui, /finance\.retryCreditNoteLines/)
  assert.match(ui, /finance\.noCreditNoteLines/)
  assert.match(ui, /finance\.creditNoteInvalidLines/)
  assert.match(ui, /finance\.creditNoteStatus\./)
})
