import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { ClipboardList, RefreshCw, ShoppingCart, Wallet } from 'lucide-react'
import type { ThemeColors, ThemeConfig } from '../../app/config/theme'
import type { Language, TranslationKey } from '../../app/i18n'
import { formatCurrencyMinorUnits, formatMinorUnits, parseMinorUnits } from '../inventory/money'
import FinanceAdvancedActions from './FinanceAdvancedActions'
import { calculateSupplierBillReceiptLineTotal, calculateSupplierBillReceiptSelection, type SupplierBillableReceiptLine } from './supplierBillForm'

type Mode = 'sales' | 'expenses' | 'reports'
interface Props { mode: Mode; token: string | null; permissions: string[]; language: Language; theme: ThemeConfig; colors: ThemeColors; t: (key: TranslationKey) => string }
interface Item { id: string; sku: string; name: string; quantity_on_hand: number; sale_price_minor: number; cost_minor: number; is_active: boolean }
interface Customer { id: string; customer_number: string; full_name: string; phone: string }
interface Invoice { id: string; invoice_number: string; sale_number: string; customer_id: string | null; customer_name: string | null; currency_code: string; total_minor: number; base_total_minor: number; paid_base_minor: number; credited_base_minor: number; balance_base_minor: number; issued_at_utc: string }
interface CashSession { id: string; opened_at_utc: string; opening_cash_minor: number; expected_cash_minor: number; version: number; status: string }
interface FxRate { id: string; currency_code: string; rate_micros: number; effective_at_utc: string }
interface Supplier { id: string; supplier_code: string; name: string }
interface PurchaseOrder { id: string; po_number: string; supplier_id: string; status: string }
interface SupplierBill { id: string; bill_number: string; supplier_id: string; supplier_name: string; base_total_minor: number; paid_base_minor: number; balance_base_minor: number; status: string; due_at_utc: string | null }
interface SupplierCreditNote { id: string; credit_note_number: string; supplier_bill_id: string; bill_number: string; supplier_id: string; supplier_name: string; currency_code: string; total_minor: number; base_total_minor: number; status: string; reason: string; created_at_utc: string; posted_at_utc: string | null; version: number }
interface SupplierCreditBalance { id: string; credit_note_number: string; source_bill_number: string; supplier_id: string; supplier_name: string; available_base_minor: number }
interface SupplierCreditNoteBillLine { supplier_bill_line_id: string; purchase_receipt_line_id: string | null; inventory_item_id: string; sku_snapshot: string; name_snapshot: string; invoiced_quantity: number; credited_quantity: number; remaining_quantity: number; unit_cost_minor: number; amount_minor: number; base_amount_minor: number }
interface Summary { sales_base_minor: number; payments_base_minor: number; receivables_base_minor: number; payables_base_minor: number; expenses_minor: number; refunds_base_minor: number }
interface FinanceReport { sales_base_minor: number; credit_notes_base_minor: number; net_sales_base_minor: number; cogs_base_minor: number; gross_profit_base_minor: number; payments_base_minor: number; refunds_base_minor: number; expenses_base_minor: number; supplier_payments_base_minor: number; net_cash_flow_base_minor: number; receivables_base_minor: number; payables_base_minor: number }

const localeFor: Record<Language, string> = { en: 'en-DZ', ar: 'ar-DZ', fr: 'fr-DZ' }
const money = (amount: number, language: Language) => formatCurrencyMinorUnits(amount, localeFor[language], 'DZD')

export default function FinanceWorkspace({ mode, token, permissions, language, theme, colors, t }: Props) {
  const [items, setItems] = useState<Item[]>([])
  const [invoices, setInvoices] = useState<Invoice[]>([])
  const [fxRates, setFxRates] = useState<FxRate[]>([])
  const [currency, setCurrency] = useState<'DZD'|'EUR'|'USD'>('DZD')
  const [customers, setCustomers] = useState<Customer[]>([])
  const [customerId, setCustomerId] = useState('')
  const [cashSession, setCashSession] = useState<CashSession | null>(null)
  const [suppliers, setSuppliers] = useState<Supplier[]>([])
  const [purchaseOrders, setPurchaseOrders] = useState<PurchaseOrder[]>([])
  const [billPurchaseOrderId, setBillPurchaseOrderId] = useState('')
  const [billableReceiptLines, setBillableReceiptLines] = useState<SupplierBillableReceiptLine[]>([])
  const [billLineQuantities, setBillLineQuantities] = useState<Record<string, string>>({})
  const [billReceiptLinesLoading, setBillReceiptLinesLoading] = useState(false)
  const [billReceiptLinesError, setBillReceiptLinesError] = useState(false)
  const billReceiptRequestId = useRef(0)
  const [bills, setBills] = useState<SupplierBill[]>([])
  const [supplierCreditNotes, setSupplierCreditNotes] = useState<SupplierCreditNote[]>([])
  const [supplierCreditBalances, setSupplierCreditBalances] = useState<SupplierCreditBalance[]>([])
  const [applyCreditNoteId, setApplyCreditNoteId] = useState('')
  const [applyCreditBillId, setApplyCreditBillId] = useState('')
  const [applyCreditAmount, setApplyCreditAmount] = useState('')
  const [creditBillId, setCreditBillId] = useState('')
  const [creditBillLines, setCreditBillLines] = useState<SupplierCreditNoteBillLine[]>([])
  const [creditLineQuantities, setCreditLineQuantities] = useState<Record<string,string>>({})
  const [creditNoteNumber, setCreditNoteNumber] = useState('')
  const [creditReason, setCreditReason] = useState('')
  const [creditLinesLoading, setCreditLinesLoading] = useState(false)
  const [creditLinesError, setCreditLinesError] = useState(false)
  const [summary, setSummary] = useState<Summary | null>(null)
  const [financeReport, setFinanceReport] = useState<FinanceReport | null>(null)
  const [reportFromDate, setReportFromDate] = useState('')
  const [reportToDate, setReportToDate] = useState('')
  const [cart, setCart] = useState<Array<{ itemId: string; quantity: number }>>([])
  const [discount, setDiscount] = useState('0')
  const [selectedInvoice, setSelectedInvoice] = useState('')
  const [paymentAmount, setPaymentAmount] = useState('')
  const [paymentMethod, setPaymentMethod] = useState('cash')
  const [openingAmount, setOpeningAmount] = useState('0')
  const [actualAmount, setActualAmount] = useState('')
  const [expenseNumber, setExpenseNumber] = useState('')
  const [expenseCategory, setExpenseCategory] = useState('')
  const [expenseDescription, setExpenseDescription] = useState('')
  const [expenseAmount, setExpenseAmount] = useState('')
  const [expenseMethod, setExpenseMethod] = useState('cash')
  const [supplierId, setSupplierId] = useState('')
  const [billNumber, setBillNumber] = useState('')
  const [billPaymentAmounts, setBillPaymentAmounts] = useState<Record<string,string>>({})
  const [billDescription, setBillDescription] = useState('')
  const [billAmount, setBillAmount] = useState('')
  const [billDueDate, setBillDueDate] = useState('')
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')

  const can = (permission: string) => permissions.includes(permission)
  const canReadSales = can('sales.read')
  const canCreateSales = can('sales.create')
  const canManagePayments = can('payments.manage')
  const canManageCash = can('cash.manage')
  const canReadCash = can('cash.read') || canManageCash
  const canManageExpenses = can('expenses.manage')
  const canReadBills = can('supplier_payables.read') || can('supplier_payables.manage')
  const canManageBills = can('supplier_payables.manage')
  const canReadReports = can('reports.read')
  const cardStyle = { background: colors.surface, borderColor: colors.border }
  const buttonStyle = { background: theme.primary, color: '#fff' }
  const format = (n: number) => money(n, language)
  const rateFor = (code: string) => fxRates.find(rate => rate.currency_code === code)?.rate_micros
  const toCurrency = useCallback((amount: number) => { const rate = fxRates.find(value => value.currency_code === currency)?.rate_micros; return currency === 'DZD' ? amount : rate ? Number(BigInt(amount) * 1_000_000n / BigInt(rate)) : 0 }, [currency, fxRates])
  const formatFor = (amount: number, code: string) => formatCurrencyMinorUnits(amount, localeFor[language], code)

  const loadSales = useCallback(async () => {
    if (!isTauri() || !token) return
    if (permissions.includes('inventory.read')) {
      const inventory = await invoke<Item[]>('list_inventory_items', { token, search: null, category: null, lowStockOnly: false, includeInactive: false, limit: 100, offset: 0 })
      setItems(inventory)
    }
    if (permissions.includes('customers.read')) setCustomers(await invoke<Customer[]>('list_customers', { token, includeArchived: false, limit: 100, offset: 0 }))
    if (canReadSales) {
      setInvoices(await invoke<Invoice[]>('list_invoices', { token, limit: 100, offset: 0 }))
      setFxRates(await invoke<FxRate[]>('list_fx_rates', { token, limit: 50 }))
    }
    if (canReadCash) setCashSession(await invoke<CashSession | null>('get_open_cash_register', { token }))
  }, [token, canReadSales, canReadCash, permissions])

  const loadBills = useCallback(async () => {
    if (!isTauri() || !token) return
    if (canReadBills) {
      const [billRows, creditRows] = await Promise.all([
        invoke<SupplierBill[]>('list_supplier_bills', { token, limit: 100, offset: 0 }),
        invoke<SupplierCreditNote[]>('list_supplier_credit_notes', { token, limit: 100, offset: 0 }),
      ])
      setBills(billRows)
      setSupplierCreditNotes(creditRows)
      setSupplierCreditBalances(await invoke<SupplierCreditBalance[]>('list_supplier_credit_balances', { token, limit: 100, offset: 0 }))
    }
    if (permissions.includes('purchasing.read')) {
      const [supplierRows, orderRows] = await Promise.all([
        invoke<Supplier[]>('list_suppliers', { token, search: null, includeInactive: false, limit: 100, offset: 0 }),
        invoke<PurchaseOrder[]>('list_purchase_orders', { token, status: null, limit: 100, offset: 0 }),
      ])
      setSuppliers(supplierRows)
      setPurchaseOrders(orderRows)
    }
    if (canReadCash) setCashSession(await invoke<CashSession | null>('get_open_cash_register', { token }))
  }, [token, canReadBills, canReadCash, permissions])

  const loadReports = useCallback(async () => {
    if (!isTauri() || !token || !canReadReports) return
    setSummary(await invoke<Summary>('get_finance_summary', { token }))
  }, [token, canReadReports])

  const refresh = useCallback(async () => {
    setError('')
    try {
      if (mode === 'sales') await loadSales()
      else if (mode === 'expenses') await loadBills()
      else await loadReports()
    } catch { setError(t('finance.error')) }
  }, [mode, loadSales, loadBills, loadReports, t])

  useEffect(() => { void Promise.resolve().then(refresh) }, [refresh])

  const cartTotal = useMemo(() => cart.reduce((sum, line) => {
    const item = items.find(value => value.id === line.itemId)
    return sum + (item ? toCurrency(item.sale_price_minor) * line.quantity : 0)
  }, 0), [cart, items, toCurrency])

  function addToCart(item: Item) {
    setCart(current => {
      const existing = current.find(line => line.itemId === item.id)
      if (existing) return current.map(line => line.itemId === item.id ? { ...line, quantity: Math.min(item.quantity_on_hand, line.quantity + 1) } : line)
      return [...current, { itemId: item.id, quantity: 1 }]
    })
  }

  async function submitSale() {
    if (!token || cart.length === 0) return
    const discountMinor = parseMinorUnits(discount)
    if (discountMinor === null || discountMinor > cartTotal) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError(''); setMessage('')
    try {
      const stamp = Date.now()
      const result = await invoke<{ sale_id: string; invoice_id: string; invoice_number: string; total_minor: number }>('post_pos_sale', {
        token, input: { operation_uuid: crypto.randomUUID(), sale_number: `POS-${stamp}`, invoice_number: `INV-${stamp}`, customer_id: customerId || null, currency_code: currency, discount_minor: discountMinor, lines: cart.map(line => ({ inventory_item_id: line.itemId, quantity: line.quantity })) },
      })
      setCart([]); setDiscount('0'); setCustomerId(''); setSelectedInvoice(result.invoice_id)
      setMessage(`${t('finance.salePosted')}: ${result.invoice_number} · ${formatFor(result.total_minor, currency)}`)
      await loadSales()
    } catch { setError(t('finance.saleFailed')) }
    finally { setBusy(false) }
  }

  async function submitPayment(event: FormEvent) {
    event.preventDefault()
    const invoice = invoices.find(value => value.id === selectedInvoice)
    const amount = parseMinorUnits(paymentAmount)
    if (!token || !invoice || amount === null || amount <= 0 || amount > invoice.balance_base_minor) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError(''); setMessage('')
    try {
      await invoke('record_payment', { token, input: { operation_uuid: crypto.randomUUID(), payment_number: `PAY-${Date.now()}`, customer_id: invoice.customer_id, currency_code: 'DZD', amount_minor: amount, method: paymentMethod, reference_text: null, allocations: [{ invoice_id: invoice.id, amount_base_minor: amount }] } })
      setPaymentAmount(''); setMessage(t('finance.paymentPosted')); await loadSales()
    } catch { setError(t('finance.paymentFailed')) }
    finally { setBusy(false) }
  }

  async function openCash() {
    const amount = parseMinorUnits(openingAmount)
    if (!token || amount === null) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError('')
    try { await invoke('open_cash_register', { token, openingCashMinor: amount }); setMessage(t('finance.cashOpened')); await refresh() }
    catch { setError(t('finance.cashOpenFailed')) }
    finally { setBusy(false) }
  }

  async function closeCash(event: FormEvent) {
    event.preventDefault()
    const amount = parseMinorUnits(actualAmount)
    if (!token || !cashSession || amount === null) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError('')
    try { await invoke('close_cash_register', { token, sessionId: cashSession.id, expectedVersion: cashSession.version, actualCashMinor: amount }); setActualAmount(''); setMessage(t('finance.cashClosed')); await refresh() }
    catch { setError(t('finance.cashCloseFailed')) }
    finally { setBusy(false) }
  }

  async function submitExpense(event: FormEvent) {
    event.preventDefault()
    const amount = parseMinorUnits(expenseAmount)
    if (!token || amount === null || amount <= 0) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError('')
    try {
      await invoke('create_expense', { token, input: { operation_uuid: crypto.randomUUID(), expense_number: expenseNumber, category: expenseCategory, description: expenseDescription, amount_minor: amount, method: expenseMethod, reference_text: null } })
      setExpenseNumber(''); setExpenseCategory(''); setExpenseDescription(''); setExpenseAmount(''); setMessage(t('finance.expensePosted')); await refresh()
    } catch { setError(t('finance.expenseFailed')) }
    finally { setBusy(false) }
  }

  async function selectBillPurchaseOrder(purchaseOrderId: string) {
    const requestId = ++billReceiptRequestId.current
    setBillPurchaseOrderId(purchaseOrderId)
    setBillableReceiptLines([])
    setBillLineQuantities({})
    setBillReceiptLinesError(false)
    setError('')
    if (!purchaseOrderId || !token) {
      setBillReceiptLinesLoading(false)
      return
    }
    setBillReceiptLinesLoading(true)
    try {
      const lines = await invoke<SupplierBillableReceiptLine[]>('list_supplier_billable_receipt_lines', { token, purchaseOrderId })
      if (requestId === billReceiptRequestId.current) setBillableReceiptLines(lines)
    } catch {
      if (requestId === billReceiptRequestId.current) setBillReceiptLinesError(true)
    } finally {
      if (requestId === billReceiptRequestId.current) setBillReceiptLinesLoading(false)
    }
  }

  const billReceiptSelection = calculateSupplierBillReceiptSelection(billableReceiptLines, billLineQuantities)
  const billReceiptTotal = billReceiptSelection?.totalMinor ?? 0

  async function submitBill(event: FormEvent) {
    event.preventDefault()
    const selectedLines = billReceiptSelection?.lines ?? []
    const amount = billPurchaseOrderId ? billReceiptSelection?.totalMinor ?? null : parseMinorUnits(billAmount)
    if (!token || !supplierId || amount === null || amount <= 0 || !Number.isSafeInteger(amount) || billReceiptLinesLoading || (billPurchaseOrderId && (!billReceiptSelection || selectedLines.length === 0))) {
      setError(billPurchaseOrderId ? t('finance.quantityMustBeWithinRemaining') : t('finance.invalidAmount'))
      return
    }
    setBusy(true); setError('')
    try {
      await invoke('create_supplier_bill', { token, input: { bill_number: billNumber, supplier_id: supplierId, purchase_order_id: billPurchaseOrderId || null, currency_code: 'DZD', total_minor: amount, lines: billPurchaseOrderId ? selectedLines : null, due_at_utc: billDueDate ? new Date(`${billDueDate}T23:59:59Z`).toISOString() : null, description: billDescription } })
      setBillNumber(''); setBillDescription(''); setBillAmount(''); setBillDueDate(''); setBillPurchaseOrderId(''); setBillableReceiptLines([]); setBillLineQuantities({}); setMessage(t('finance.billPosted')); await loadBills()
    } catch { setError(t('finance.billFailed')) }
    finally { setBusy(false) }
  }

  async function submitReport(event: FormEvent) {
    event.preventDefault()
    if (!token || !reportFromDate || !reportToDate) { setError(t('finance.invalidAmount')); return }
    const start = new Date(`${reportFromDate}T00:00:00`)
    const end = new Date(`${reportToDate}T00:00:00`); end.setDate(end.getDate() + 1)
    if (!Number.isFinite(start.getTime()) || !Number.isFinite(end.getTime()) || start >= end) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError('')
    try { setFinanceReport(await invoke<FinanceReport>('get_finance_report', { token, input: { from_utc: start.toISOString(), to_utc: end.toISOString() } })) }
    catch { setError(t('finance.reportFailed')) }
    finally { setBusy(false) }
  }

  async function closeDay() {
    if (!token) return
    const now = new Date()
    const start = new Date(now); start.setHours(0, 0, 0, 0)
    const end = new Date(start); end.setDate(end.getDate() + 1)
    const date = [now.getFullYear(), String(now.getMonth() + 1).padStart(2, '0'), String(now.getDate()).padStart(2, '0')].join('-')
    setBusy(true); setError('')
    try { await invoke('create_daily_closing', { token, input: { closing_date: date, from_utc: start.toISOString(), to_utc: end.toISOString() } }); setMessage(t('finance.dailyClosingPosted')); await loadReports() }
    catch { setError(t('finance.dailyClosingFailed')) }
    finally { setBusy(false) }
  }

  async function payBill(bill: SupplierBill) {
    if (!token || bill.balance_base_minor <= 0) return
    const entered = billPaymentAmounts[bill.id]
    const amount = entered ? parseMinorUnits(entered) : bill.balance_base_minor
    if (amount === null || amount <= 0 || amount > bill.balance_base_minor) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError('')
    try {
      await invoke('record_supplier_payment', { token, input: { operation_uuid: crypto.randomUUID(), payment_number: `SPAY-${crypto.randomUUID()}`, supplier_id: bill.supplier_id, amount_base_minor: amount, method: paymentMethod, reference_text: null, allocations: [{ supplier_bill_id: bill.id, amount_base_minor: amount }] } })
      setMessage(t('finance.supplierPaymentPosted')); setBillPaymentAmounts(values=>({...values,[bill.id]:''})); await loadBills()
    } catch { setError(t('finance.supplierPaymentFailed')) }
    finally { setBusy(false) }
  }

  async function selectCreditBill(supplierBillId: string) {
    setCreditBillId(supplierBillId); setCreditBillLines([]); setCreditLineQuantities({}); setCreditLinesError(false)
    if (!token || !supplierBillId) return
    setCreditLinesLoading(true)
    try { setCreditBillLines(await invoke<SupplierCreditNoteBillLine[]>('list_supplier_credit_note_bill_lines', { token, supplierBillId })) }
    catch { setCreditLinesError(true) } finally { setCreditLinesLoading(false) }
  }
  async function submitSupplierCreditNote(event: FormEvent) {
    event.preventDefault()
    if (!token || !creditBillId) return
    const lines = creditBillLines.flatMap(line => {
      const raw=creditLineQuantities[line.supplier_bill_line_id]??''
      if (!raw.trim()) return []
      const quantity=Number(raw)
      return Number.isSafeInteger(quantity)&&quantity>0&&quantity<=line.remaining_quantity
        ? [{supplier_bill_line_id:line.supplier_bill_line_id,credited_quantity:quantity}]
        : [{supplier_bill_line_id:line.supplier_bill_line_id,credited_quantity:-1}]
    })
    if (!creditNoteNumber.trim()||!creditReason.trim()||lines.length===0||lines.some(line=>line.credited_quantity<=0)) { setError(t('finance.creditNoteInvalidLines')); return }
    setBusy(true);setError('')
    try {
      const draft=await invoke<SupplierCreditNote>('create_supplier_credit_note',{token,input:{credit_note_number:creditNoteNumber,supplier_bill_id:creditBillId,reason:creditReason,lines}})
      await invoke('post_supplier_credit_note',{token,creditNoteId:draft.id,expectedVersion:draft.version})
      setCreditNoteNumber('');setCreditReason('');setCreditBillId('');setCreditBillLines([]);setCreditLineQuantities({})
      setMessage(t('finance.supplierCreditNotePosted'));await loadBills()
    } catch { setError(t('finance.supplierCreditNoteFailed'));await loadBills().catch(()=>undefined) }
    finally { setBusy(false) }
  }
  async function applySupplierCredit() {
    const source = supplierCreditBalances.find(note => note.id === applyCreditNoteId)
    const target = bills.find(bill => bill.id === applyCreditBillId)
    const sourceNote = supplierCreditNotes.find(note => note.id === applyCreditNoteId)
    const amount = parseMinorUnits(applyCreditAmount)
    if (!token || !source || !sourceNote || !target || source.supplier_id !== target.supplier_id
      || target.id === sourceNote.supplier_bill_id || amount === null || amount <= 0
      || amount > source.available_base_minor || amount > target.balance_base_minor) {
      setError(t('finance.supplierCreditAllocationInvalid')); return
    }
    setBusy(true); setError('')
    try {
      await invoke('apply_supplier_credit_to_bill', {
        token,
        input: { operation_uuid: crypto.randomUUID(), supplier_credit_note_id: source.id,
          supplier_bill_id: target.id, amount_base_minor: amount },
      })
      setApplyCreditNoteId(''); setApplyCreditBillId(''); setApplyCreditAmount('')
      setMessage(t('finance.supplierCreditAllocationPosted'))
      await loadBills()
    } catch {
      setError(t('finance.supplierCreditAllocationFailed'))
      await loadBills().catch(() => undefined)
    } finally { setBusy(false) }
  }

  async function cancelSupplierCreditNote(note: SupplierCreditNote) {
    if (!token||note.status!=='draft') return
    setBusy(true);setError('')
    try { await invoke('cancel_supplier_credit_note',{token,creditNoteId:note.id,expectedVersion:note.version});setMessage(t('finance.supplierCreditNoteCancelled'));await loadBills() }
    catch { setError(t('finance.supplierCreditNoteFailed')) } finally { setBusy(false) }
  }

  if (!isTauri()) return <section className="rounded-2xl border p-8 text-center" style={cardStyle}>{t('finance.desktopOnly')}</section>

  const header = mode === 'sales' ? t('page.invoices') : mode === 'expenses' ? t('page.expenses') : t('page.reports')
  return (
    <section className="space-y-6" dir={language === 'ar' ? 'rtl' : 'ltr'}>
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div><h1 className="text-2xl font-bold">{header}</h1><p className="mt-1 text-sm" style={{ color: colors.muted }}>{t('finance.description')}</p></div>
        <button onClick={() => void refresh()} disabled={busy} className="inline-flex items-center gap-2 rounded-xl border px-3 py-2 text-sm" style={cardStyle}><RefreshCw size={16}/>{t('finance.refresh')}</button>
      </header>
      {error && <p role="alert" className="rounded-xl border border-red-300 bg-red-50 p-3 text-sm text-red-700">{error}</p>}
      {message && <p role="status" className="rounded-xl border p-3 text-sm" style={{ borderColor: theme.primary, color: theme.primary }}>{message}</p>}

      {mode === 'sales' && (
        <>
          {canReadCash && <section className="rounded-2xl border p-4" style={cardStyle}>
            <div className="flex items-center justify-between gap-3"><h2 className="font-semibold flex items-center gap-2"><Wallet size={18}/>{t('finance.cashRegister')}</h2>
              {cashSession ? <span className="text-sm">{t('finance.expectedCash')}: <strong>{format(cashSession.expected_cash_minor)}</strong></span> : <span className="text-sm" style={{color:colors.muted}}>{t('finance.noOpenCash')}</span>}
            </div>
            {cashSession && canManageCash ? <form onSubmit={closeCash} className="mt-3 flex flex-wrap gap-2"><input value={actualAmount} onChange={e=>setActualAmount(e.target.value)} inputMode="decimal" placeholder={t('finance.actualCash')} className="min-w-0 flex-1 rounded-lg border px-3 py-2" style={cardStyle}/><button disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={buttonStyle}>{t('finance.closeCash')}</button></form>
              : !cashSession && canManageCash ? <div className="mt-3 flex flex-wrap gap-2"><input value={openingAmount} onChange={e=>setOpeningAmount(e.target.value)} inputMode="decimal" placeholder={t('finance.openingCash')} className="min-w-0 flex-1 rounded-lg border px-3 py-2" style={cardStyle}/><button onClick={()=>void openCash()} disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={buttonStyle}>{t('finance.openCash')}</button></div> : null}
          </section>}
          {canCreateSales && <div className="grid gap-5 xl:grid-cols-[1.2fr_0.8fr]">
            <section className="rounded-2xl border p-4" style={cardStyle}>
              <h2 className="mb-3 flex items-center gap-2 font-semibold"><ShoppingCart size={18}/>{t('finance.pos')}</h2>
              <div className="grid gap-2 sm:grid-cols-2">
                {items.map(item=><button key={item.id} onClick={()=>addToCart(item)} disabled={item.quantity_on_hand<=0} className="rounded-xl border p-3 text-start disabled:opacity-40" style={{borderColor:colors.border}}>
                  <span className="block font-medium">{item.name}</span><span className="mt-1 block text-xs" style={{color:colors.muted}}>{item.sku} · {t('finance.stock')}: {item.quantity_on_hand}</span><span className="mt-2 block text-sm font-semibold">{formatFor(toCurrency(item.sale_price_minor), currency)}</span>
                </button>)}
              </div>
            </section>
            <section className="rounded-2xl border p-4" style={cardStyle}>
              <h2 className="mb-3 font-semibold">{t('finance.cart')}</h2>
              {cart.length===0 ? <p className="text-sm" style={{color:colors.muted}}>{t('finance.cartEmpty')}</p> : <div className="space-y-3">{cart.map(line=>{const item=items.find(v=>v.id===line.itemId);if(!item)return null;return <div key={line.itemId} className="flex items-center justify-between gap-2 border-b pb-2" style={{borderColor:colors.border}}><div className="min-w-0"><p className="truncate text-sm font-medium">{item.name}</p><p className="text-xs" style={{color:colors.muted}}>{format(item.sale_price_minor)} × {line.quantity}</p></div><div className="flex items-center gap-2"><button onClick={()=>setCart(c=>c.map(x=>x.itemId===line.itemId?{...x,quantity:Math.max(1,x.quantity-1)}:x))} className="rounded border px-2">−</button><span>{line.quantity}</span><button onClick={()=>setCart(c=>c.map(x=>x.itemId===line.itemId?{...x,quantity:Math.min(item.quantity_on_hand,x.quantity+1)}:x))} className="rounded border px-2">+</button><button onClick={()=>setCart(c=>c.filter(x=>x.itemId!==line.itemId))} className="text-xs text-red-600">{t('finance.remove')}</button></div></div>})}
                <div className="flex items-center justify-between"><span>{t('finance.subtotal')}</span><strong>{format(cartTotal)}</strong></div>
                <label className="block text-sm">{t('finance.discount')} ({currency})<input value={discount} onChange={e=>setDiscount(e.target.value)} inputMode="decimal" className="mt-1 w-full rounded-lg border px-3 py-2" style={cardStyle}/></label>
                <label className="block text-sm">{t('finance.currency')}<select value={currency} onChange={e=>setCurrency(e.target.value as 'DZD'|'EUR'|'USD')} className="mt-1 w-full rounded-lg border px-3 py-2" style={cardStyle}><option value="DZD">DZD</option><option value="EUR" disabled={!rateFor('EUR')}>EUR</option><option value="USD" disabled={!rateFor('USD')}>USD</option></select></label>
                <label className="block text-sm">{t('finance.customer')}<select value={customerId} onChange={e=>setCustomerId(e.target.value)} className="mt-1 w-full rounded-lg border px-3 py-2" style={cardStyle}><option value="">{t('finance.walkIn')}</option>{customers.map(customer=><option key={customer.id} value={customer.id}>{customer.full_name} · {customer.phone}</option>)}</select></label>
                <p className="text-xs" style={{color:colors.muted}}>{t('finance.currencyNote')}</p>
                <button onClick={()=>void submitSale()} disabled={busy||cart.length===0} className="w-full rounded-xl px-4 py-3 text-sm font-semibold disabled:opacity-50" style={buttonStyle}>{t('finance.completeSale')}</button>
              </div>}
            </section>
          </div>}
          {canReadSales && <section className="rounded-2xl border p-4" style={cardStyle}>
            <h2 className="mb-3 flex items-center gap-2 font-semibold"><ClipboardList size={18}/>{t('finance.invoices')}</h2>
            <div className="overflow-x-auto"><table className="w-full text-sm"><thead><tr className="text-start" style={{color:colors.muted}}><th className="p-2 text-start">{t('finance.invoice')}</th><th className="p-2 text-start">{t('finance.customer')}</th><th className="p-2 text-end">{t('finance.total')}</th><th className="p-2 text-end">{t('finance.balance')}</th></tr></thead><tbody>{invoices.map(invoice=><tr key={invoice.id} className="border-t" style={{borderColor:colors.border}}><td className="p-2"><button onClick={()=>setSelectedInvoice(invoice.id)} className="underline">{invoice.invoice_number}</button></td><td className="p-2">{invoice.customer_name??t('finance.walkIn')}</td><td className="p-2 text-end">{formatFor(invoice.total_minor, invoice.currency_code)}</td><td className="p-2 text-end">{format(invoice.balance_base_minor)}</td></tr>)}</tbody></table></div>
            {canManagePayments && <form onSubmit={submitPayment} className="mt-4 grid gap-2 md:grid-cols-4">
              <select value={selectedInvoice} onChange={e=>setSelectedInvoice(e.target.value)} required className="rounded-lg border px-3 py-2" style={cardStyle}><option value="">{t('finance.selectInvoice')}</option>{invoices.filter(v=>v.balance_base_minor>0).map(v=><option key={v.id} value={v.id}>{v.invoice_number} · {format(v.balance_base_minor)}</option>)}</select>
              <input value={paymentAmount} onChange={e=>setPaymentAmount(e.target.value)} inputMode="decimal" placeholder={t('finance.paymentAmount')} className="rounded-lg border px-3 py-2" style={cardStyle}/>
              <select value={paymentMethod} onChange={e=>setPaymentMethod(e.target.value)} className="rounded-lg border px-3 py-2" style={cardStyle}><option value="cash">{t('finance.cash')}</option><option value="bank_transfer">{t('finance.bankTransfer')}</option><option value="card">{t('finance.card')}</option><option value="mobile">{t('finance.mobile')}</option><option value="other">{t('finance.other')}</option></select>
              <button disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={buttonStyle}>{t('finance.recordPayment')}</button>
            </form>}
            {canManageBills && supplierCreditBalances.length > 0 && <form onSubmit={event => { event.preventDefault(); void applySupplierCredit() }} className="space-y-3 rounded-xl border p-3" style={{borderColor:colors.border}}>
              <h3 className="font-semibold">{t('finance.applySupplierCredit')}</h3>
              <div className="grid gap-2 md:grid-cols-3">
                <select required value={applyCreditNoteId} onChange={event => { setApplyCreditNoteId(event.target.value); setApplyCreditBillId('') }} className="rounded-lg border px-3 py-2" style={cardStyle}>
                  <option value="">{t('finance.selectSupplierCredit')}</option>
                  {supplierCreditBalances.map(note => <option key={note.id} value={note.id}>{note.credit_note_number} · {note.supplier_name} · {format(note.available_base_minor)}</option>)}
                </select>
                <select required value={applyCreditBillId} onChange={event => setApplyCreditBillId(event.target.value)} disabled={!applyCreditNoteId} className="rounded-lg border px-3 py-2" style={cardStyle}>
                  <option value="">{t('finance.selectTargetBill')}</option>
                  {bills.filter(bill => {
                    const source = supplierCreditBalances.find(note => note.id === applyCreditNoteId)
                    const sourceNote = supplierCreditNotes.find(note => note.id === applyCreditNoteId)
                    return source && sourceNote && bill.supplier_id === source.supplier_id && bill.id !== sourceNote.supplier_bill_id && bill.balance_base_minor > 0
                  }).map(bill => <option key={bill.id} value={bill.id}>{bill.bill_number} · {format(bill.balance_base_minor)}</option>)}
                </select>
                <input required value={applyCreditAmount} onChange={event => setApplyCreditAmount(event.target.value)} inputMode="decimal" placeholder={t('finance.supplierCreditAmount')} className="rounded-lg border px-3 py-2" style={cardStyle}/>
              </div>
              <button disabled={busy || !applyCreditNoteId || !applyCreditBillId} className="rounded-lg px-4 py-2 text-sm" style={buttonStyle}>{t('finance.postSupplierCreditAllocation')}</button>
            </form>}
          </section>}
        </>
      )}

      {mode === 'sales' && <FinanceAdvancedActions token={token} permissions={permissions} language={language} theme={theme} colors={colors} t={t} />}

      {mode === 'expenses' && (
        <>
          {canReadCash && <section className="rounded-2xl border p-4" style={cardStyle}>
            <div className="flex items-center justify-between gap-3"><h2 className="font-semibold flex items-center gap-2"><Wallet size={18}/>{t('finance.cashRegister')}</h2>{cashSession ? <span className="text-sm">{t('finance.expectedCash')}: <strong>{format(cashSession.expected_cash_minor)}</strong></span> : <span className="text-sm" style={{color:colors.muted}}>{t('finance.noOpenCash')}</span>}</div>
            {cashSession && canManageCash ? <form onSubmit={closeCash} className="mt-3 flex flex-wrap gap-2"><input value={actualAmount} onChange={e=>setActualAmount(e.target.value)} inputMode="decimal" placeholder={t('finance.actualCash')} className="min-w-0 flex-1 rounded-lg border px-3 py-2" style={cardStyle}/><button disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={buttonStyle}>{t('finance.closeCash')}</button></form>
              : !cashSession && canManageCash ? <div className="mt-3 flex flex-wrap gap-2"><input value={openingAmount} onChange={e=>setOpeningAmount(e.target.value)} inputMode="decimal" placeholder={t('finance.openingCash')} className="min-w-0 flex-1 rounded-lg border px-3 py-2" style={cardStyle}/><button onClick={()=>void openCash()} disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={buttonStyle}>{t('finance.openCash')}</button></div> : null}
          </section>}
          {canManageExpenses && <form onSubmit={submitExpense} className="rounded-2xl border p-4 space-y-3" style={cardStyle}>
            <h2 className="font-semibold">{t('finance.newExpense')}</h2>
            <div className="grid gap-3 md:grid-cols-2"><input required value={expenseNumber} onChange={e=>setExpenseNumber(e.target.value)} placeholder={t('finance.documentNumber')} className="rounded-lg border px-3 py-2" style={cardStyle}/><input required value={expenseCategory} onChange={e=>setExpenseCategory(e.target.value)} placeholder={t('finance.category')} className="rounded-lg border px-3 py-2" style={cardStyle}/><input required value={expenseDescription} onChange={e=>setExpenseDescription(e.target.value)} placeholder={t('finance.descriptionField')} className="rounded-lg border px-3 py-2" style={cardStyle}/><input required value={expenseAmount} onChange={e=>setExpenseAmount(e.target.value)} inputMode="decimal" placeholder={t('finance.amount')} className="rounded-lg border px-3 py-2" style={cardStyle}/><select value={expenseMethod} onChange={e=>setExpenseMethod(e.target.value)} className="rounded-lg border px-3 py-2" style={cardStyle}><option value="cash">{t('finance.cash')}</option><option value="bank_transfer">{t('finance.bankTransfer')}</option><option value="card">{t('finance.card')}</option><option value="mobile">{t('finance.mobile')}</option><option value="other">{t('finance.other')}</option></select></div>
            <button disabled={busy} className="rounded-xl px-4 py-2 text-sm" style={buttonStyle}>{t('finance.postExpense')}</button>
          </form>}
          {canManageBills && <form onSubmit={submitBill} className="rounded-2xl border p-4 space-y-3" style={cardStyle}>
            <h2 className="font-semibold">{t('finance.newSupplierBill')}</h2>
            <div className="grid gap-3 md:grid-cols-2"><select required value={supplierId} onChange={e=>{setSupplierId(e.target.value);void selectBillPurchaseOrder('')}} className="rounded-lg border px-3 py-2" style={cardStyle}><option value="">{t('finance.selectSupplier')}</option>{suppliers.map(s=><option key={s.id} value={s.id}>{s.name} · {s.supplier_code}</option>)}</select>{permissions.includes('purchasing.read')&&<select value={billPurchaseOrderId} onChange={e=>void selectBillPurchaseOrder(e.target.value)} className="rounded-lg border px-3 py-2" style={cardStyle}><option value="">{t('finance.purchaseOrderLink')}</option>{purchaseOrders.filter(order=>order.supplier_id===supplierId&&['partially_received','received'].includes(order.status)).map(order=><option key={order.id} value={order.id}>{order.po_number}</option>)}</select>}{billPurchaseOrderId&&<div className="md:col-span-2 space-y-2 rounded-xl border p-3" style={{borderColor:colors.border}}>
              <p className="text-sm font-medium">{t('finance.purchaseOrderLineNote')}</p><p className="text-xs" style={{color:colors.muted}}>{t('finance.quantityMustBeWithinRemaining')}</p>
              {billReceiptLinesLoading?<p className="text-sm" role="status" style={{color:colors.muted}}>{t('finance.receiptLinesLoading')}</p>:billReceiptLinesError?<div className="flex flex-wrap items-center gap-3 text-sm" role="alert"><span>{t('finance.receiptLinesLoadFailed')}</span><button type="button" disabled={busy} onClick={()=>void selectBillPurchaseOrder(billPurchaseOrderId)} className="underline">{t('finance.refreshReceiptLines')}</button></div>:billableReceiptLines.length===0?<p className="text-sm" style={{color:colors.muted}}>{t('finance.noBillableReceiptLines')}</p>:billableReceiptLines.map(line=>{ const lineTotal = calculateSupplierBillReceiptLineTotal(line, billLineQuantities[line.purchase_receipt_line_id] ?? ''); return <div key={line.purchase_receipt_line_id} className="grid grid-cols-1 gap-2 border-b py-2 text-sm md:grid-cols-[minmax(0,1fr)_7rem_8rem]" style={{borderColor:colors.border}}>
                <div><p className="font-medium">{line.sku_snapshot} · {line.name_snapshot}</p><p style={{color:colors.muted}}>{t('finance.receiptNumber')}: {line.receipt_number}</p><p className="text-xs" style={{color:colors.muted}}>{t('finance.receivedQuantity')}: {line.received_quantity} · {t('finance.alreadyInvoiced')}: {line.invoiced_quantity} · {t('finance.returnedQuantity')}: {line.returned_quantity} · {t('finance.remaining')}: {line.remaining_quantity}</p><p className="text-xs" style={{color:colors.muted}}>{t('finance.unitCost')}: {formatFor(line.unit_cost_minor,'DZD')}</p></div>
                <input type="number" min="0" max={line.remaining_quantity} step="1" value={billLineQuantities[line.purchase_receipt_line_id]??''} onChange={e=>setBillLineQuantities(values=>({...values,[line.purchase_receipt_line_id]:e.target.value}))} disabled={line.remaining_quantity<=0} placeholder="0" aria-label={`${t('finance.invoiceQuantity')} — ${line.name_snapshot}`} className="rounded-lg border px-3 py-2" style={cardStyle}/>
                <p className="self-center text-end" aria-label={t('finance.lineTotal')}>{lineTotal === null ? t('finance.invalidAmount') : formatFor(lineTotal, 'DZD')}</p>
              </div>})}
            </div>}<input required value={billNumber} onChange={e=>setBillNumber(e.target.value)} placeholder={t('finance.billNumber')} className="rounded-lg border px-3 py-2" style={cardStyle}/><input required value={billDescription} onChange={e=>setBillDescription(e.target.value)} placeholder={t('finance.descriptionField')} className="rounded-lg border px-3 py-2" style={cardStyle}/><input required aria-label={t('finance.amount')} value={billPurchaseOrderId ? formatMinorUnits(billReceiptTotal) : billAmount} onChange={e=>setBillAmount(e.target.value)} readOnly={Boolean(billPurchaseOrderId)} inputMode="decimal" placeholder={t('finance.amount')} aria-describedby={billPurchaseOrderId ? 'supplier-bill-calculated-total' : undefined} className="rounded-lg border px-3 py-2" style={cardStyle}/>{billPurchaseOrderId&&<p id="supplier-bill-calculated-total" className="text-xs md:col-span-2" style={{color:colors.muted}}>{t('finance.calculatedBillTotal')}</p>}<input type="date" value={billDueDate} onChange={e=>setBillDueDate(e.target.value)} className="rounded-lg border px-3 py-2" style={cardStyle}/></div>
            <button disabled={busy || billReceiptLinesLoading || (Boolean(billPurchaseOrderId) && (!billReceiptSelection || billReceiptSelection.lines.length===0 || billReceiptSelection.totalMinor<=0))} className="rounded-xl px-4 py-2 text-sm" style={buttonStyle}>{t('finance.postBill')}</button>
          </form>}
          {canReadBills && <section className="rounded-2xl border p-4 space-y-4" style={cardStyle}>
            <h2 className="font-semibold">{t('finance.supplierBills')}</h2>
            <div className="overflow-x-auto"><table className="w-full text-sm"><thead><tr style={{color:colors.muted}}><th className="p-2 text-start">{t('finance.billNumber')}</th><th className="p-2 text-start">{t('finance.supplier')}</th><th className="p-2 text-end">{t('finance.balance')}</th><th className="p-2 text-end">{t('finance.status')}</th><th/></tr></thead><tbody>{bills.map(b=><tr key={b.id} className="border-t" style={{borderColor:colors.border}}><td className="p-2">{b.bill_number}</td><td className="p-2">{b.supplier_name}</td><td className="p-2 text-end">{format(b.balance_base_minor)}</td><td className="p-2 text-end">{t(`finance.billStatus.${b.status}` as TranslationKey)}</td><td className="p-2 text-end"><div className="flex flex-wrap items-center justify-end gap-2">{canManageBills&&b.balance_base_minor>0&&<><input aria-label={t('finance.partialPaymentAmount')} value={billPaymentAmounts[b.id]??''} onChange={e=>setBillPaymentAmounts(values=>({...values,[b.id]:e.target.value}))} inputMode="decimal" placeholder={format(b.balance_base_minor)} className="w-28 rounded-lg border px-2 py-1 text-end" style={cardStyle}/><button onClick={()=>void payBill(b)} disabled={busy} className="underline">{t('finance.payBill')}</button></>}{canManageBills&&b.status!=='cancelled'&&<button type="button" onClick={()=>void selectCreditBill(b.id)} disabled={busy} className="underline">{t('finance.createSupplierCreditNote')}</button>}</div></td></tr>)}</tbody></table></div>
            {canManageBills&&creditBillId&&<form onSubmit={submitSupplierCreditNote} className="space-y-3 rounded-xl border p-3" style={{borderColor:colors.border}}>
              <h3 className="font-semibold">{t('finance.createSupplierCreditNote')} · {bills.find(b=>b.id===creditBillId)?.bill_number}</h3>
              <div className="grid gap-2 md:grid-cols-2"><input required maxLength={48} value={creditNoteNumber} onChange={e=>setCreditNoteNumber(e.target.value)} placeholder={t('finance.supplierCreditNoteNumber')} className="rounded-lg border px-3 py-2" style={cardStyle}/><input required maxLength={500} value={creditReason} onChange={e=>setCreditReason(e.target.value)} placeholder={t('finance.creditNoteReason')} className="rounded-lg border px-3 py-2" style={cardStyle}/></div>
              {creditLinesLoading?<p role="status" className="text-sm">{t('finance.creditNoteLinesLoading')}</p>:creditLinesError?<div role="alert" className="flex gap-3 text-sm"><span>{t('finance.creditNoteLinesFailed')}</span><button type="button" className="underline" onClick={()=>void selectCreditBill(creditBillId)}>{t('finance.retryCreditNoteLines')}</button></div>:creditBillLines.length===0?<p className="text-sm" style={{color:colors.muted}}>{t('finance.noCreditNoteLines')}</p>:creditBillLines.map(line=><div key={line.supplier_bill_line_id} className="grid gap-2 border-b py-2 text-sm md:grid-cols-[minmax(0,1fr)_8rem]" style={{borderColor:colors.border}}><div><p className="font-medium">{line.sku_snapshot} · {line.name_snapshot}</p><p style={{color:colors.muted}}>{t('finance.invoicedQuantity')}: {line.invoiced_quantity} · {t('finance.creditedQuantity')}: {line.credited_quantity} · {t('finance.remainingCreditQuantity')}: {line.remaining_quantity}</p><p style={{color:colors.muted}}>{format(line.base_amount_minor)} · {t('finance.unitCost')}: {format(line.unit_cost_minor)}</p></div><input type="number" min="0" max={line.remaining_quantity} step="1" disabled={line.remaining_quantity<=0} value={creditLineQuantities[line.supplier_bill_line_id]??''} onChange={e=>setCreditLineQuantities(values=>({...values,[line.supplier_bill_line_id]:e.target.value}))} aria-label={`${t('finance.creditedQuantity')} — ${line.name_snapshot}`} placeholder="0" className="rounded-lg border px-3 py-2" style={cardStyle}/></div>)}
              <div className="flex flex-wrap gap-2"><button disabled={busy||creditLinesLoading||creditBillLines.length===0} className="rounded-lg px-4 py-2 text-sm" style={buttonStyle}>{t('finance.postSupplierCreditNote')}</button><button type="button" disabled={busy} onClick={()=>{setCreditBillId('');setCreditBillLines([]);setCreditLineQuantities({})}} className="rounded-lg border px-4 py-2 text-sm" style={{borderColor:colors.border}}>{t('common.cancel')}</button></div>
            </form>}
            <div className="space-y-2"><h3 className="font-semibold">{t('finance.supplierCreditNotes')}</h3>{supplierCreditNotes.length===0?<p className="text-sm" style={{color:colors.muted}}>{t('finance.noSupplierCreditNotes')}</p>:supplierCreditNotes.map(note=><div key={note.id} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3 text-sm" style={{borderColor:colors.border}}><span>{note.credit_note_number} · {note.bill_number} · {note.supplier_name} · {format(note.base_total_minor)}</span><span className="flex items-center gap-2">{t(`finance.creditNoteStatus.${note.status}` as TranslationKey)}{canManageBills&&note.status==='draft'&&<button type="button" disabled={busy} onClick={()=>void cancelSupplierCreditNote(note)} className="underline">{t('finance.cancelCreditNote')}</button>}</span></div>)}</div>
          </section>}
        </>
      )}

      {mode === 'reports' && (
        canReadReports && summary ? <div className="space-y-4">
          <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
            {([[t('finance.totalSales'),summary.sales_base_minor],[t('finance.paymentsReceived'),summary.payments_base_minor],[t('finance.receivables'),summary.receivables_base_minor],[t('finance.payables'),summary.payables_base_minor],[t('finance.expensesTotal'),summary.expenses_minor],[t('finance.refundsTotal'),summary.refunds_base_minor]] as Array<[string,number]>).map(([label,value])=><article key={label} className="rounded-2xl border p-5" style={cardStyle}><p className="text-sm" style={{color:colors.muted}}>{label}</p><p className="mt-2 text-2xl font-bold">{format(value)}</p></article>)}
          </div>
          <form onSubmit={submitReport} className="rounded-2xl border p-4 flex flex-wrap items-end gap-3" style={cardStyle}>
            <label className="text-sm">{t('finance.reportFrom')}<input required type="date" value={reportFromDate} onChange={e=>setReportFromDate(e.target.value)} className="mt-1 block rounded-lg border px-3 py-2" style={cardStyle}/></label>
            <label className="text-sm">{t('finance.reportTo')}<input required type="date" value={reportToDate} onChange={e=>setReportToDate(e.target.value)} className="mt-1 block rounded-lg border px-3 py-2" style={cardStyle}/></label>
            <button disabled={busy} className="rounded-xl px-4 py-2 text-sm" style={buttonStyle}>{t('finance.runReport')}</button>
          </form>
          {financeReport && <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
            {([[t('finance.netSales'),financeReport.net_sales_base_minor],[t('finance.creditNotesTotal'),financeReport.credit_notes_base_minor],[t('finance.cogs'),financeReport.cogs_base_minor],[t('finance.grossProfit'),financeReport.gross_profit_base_minor],[t('finance.periodPayments'),financeReport.payments_base_minor],[t('finance.periodRefunds'),financeReport.refunds_base_minor],[t('finance.periodExpenses'),financeReport.expenses_base_minor],[t('finance.periodSupplierPayments'),financeReport.supplier_payments_base_minor],[t('finance.netCashFlow'),financeReport.net_cash_flow_base_minor],[t('finance.receivables'),financeReport.receivables_base_minor],[t('finance.payables'),financeReport.payables_base_minor]] as Array<[string,number]>).map(([label,value])=><article key={label} className="rounded-2xl border p-4" style={cardStyle}><p className="text-sm" style={{color:colors.muted}}>{label}</p><p className="mt-2 text-xl font-semibold">{format(value)}</p></article>)}
          </div>}
          {canManageCash && <button onClick={()=>void closeDay()} disabled={busy} className="rounded-xl px-4 py-2 text-sm" style={buttonStyle}>{t('finance.closeDay')}</button>}
        </div> : <p className="rounded-xl border p-4 text-sm" style={cardStyle}>{t('finance.noReportAccess')}</p>
      )}
    </section>
  )
}
