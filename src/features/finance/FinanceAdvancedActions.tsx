import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import type { Language, TranslationKey } from '../../app/i18n'
import type { ThemeColors, ThemeConfig } from '../../app/config/theme'
import { parseMinorUnits, formatCurrencyMinorUnits } from '../inventory/money'

interface Props { token: string | null; permissions: string[]; language: Language; theme: ThemeConfig; colors: ThemeColors; t: (key: TranslationKey) => string }
interface Invoice { id: string; invoice_number: string; customer_id: string | null; customer_name: string | null; balance_base_minor: number }
interface InvoiceLine { id: string; sku_snapshot: string; name_snapshot: string; quantity: number; returned_quantity: number; available_return_quantity: number; unit_price_minor: number }
interface Payment { id: string; payment_number: string; customer_id: string | null; customer_name: string | null; base_amount_minor: number; currency_code: string; method: string; allocated_base_minor: number; refunded_base_minor: number; unallocated_base_minor: number; refundable_base_minor: number }
interface Customer { id: string; full_name: string; phone: string | null }
interface BankTransaction { id: string; transaction_number: string; direction: string; amount_minor: number; description: string; reference_text: string | null; created_at_utc: string }
interface BankReconciliation { id: string; reconciliation_number: string; period_start_utc: string; period_end_utc: string; statement_opening_minor: number; statement_closing_minor: number; book_movement_minor: number; status: string }

export default function FinanceAdvancedActions({ token, permissions, language, theme, colors, t }: Props) {
  const [invoices, setInvoices] = useState<Invoice[]>([])
  const [lines, setLines] = useState<InvoiceLine[]>([])
  const [payments, setPayments] = useState<Payment[]>([])
  const [customers, setCustomers] = useState<Customer[]>([])
  const [bankTransactions, setBankTransactions] = useState<BankTransaction[]>([])
  const [reconciliations, setReconciliations] = useState<BankReconciliation[]>([])
  const [selectedBankTxIds, setSelectedBankTxIds] = useState<string[]>([])
  const [reconciliationNumber, setReconciliationNumber] = useState('')
  const [periodStart, setPeriodStart] = useState('')
  const [periodEnd, setPeriodEnd] = useState('')
  const [statementOpening, setStatementOpening] = useState('')
  const [statementClosing, setStatementClosing] = useState('')
  const [invoiceId, setInvoiceId] = useState('')
  const [lineId, setLineId] = useState('')
  const [quantity, setQuantity] = useState('1')
  const [creditNumber, setCreditNumber] = useState('')
  const [creditReason, setCreditReason] = useState('')
  const [restock, setRestock] = useState(true)
  const [refundPaymentId, setRefundPaymentId] = useState('')
  const [allocationPaymentId, setAllocationPaymentId] = useState('')
  const [refundNumber, setRefundNumber] = useState('')
  const [refundAmount, setRefundAmount] = useState('')
  const [refundReason, setRefundReason] = useState('')
  const [refundMethod, setRefundMethod] = useState('bank_transfer')
  const [allocationInvoiceId, setAllocationInvoiceId] = useState('')
  const [allocationAmount, setAllocationAmount] = useState('')
  const [advanceCustomerId, setAdvanceCustomerId] = useState('')
  const [advanceAmount, setAdvanceAmount] = useState('')
  const [advanceMethod, setAdvanceMethod] = useState('bank_transfer')
  const [fxCurrency, setFxCurrency] = useState<'EUR'|'USD'>('EUR')
  const [fxRate, setFxRate] = useState('')
  const [fxNote, setFxNote] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')
  const can = (permission: string) => permissions.includes(permission)
  const card = { background: colors.surface, borderColor: colors.border }
  const button = { background: theme.primary, color: '#fff' }
  const fmt = (value: number) => formatCurrencyMinorUnits(value, language === 'ar' ? 'ar-DZ' : language === 'fr' ? 'fr-DZ' : 'en-DZ', 'DZD')

  const load = useCallback(async () => {
    if (!token || !isTauri()) return
    try {
      if (permissions.includes('sales.read')) setInvoices(await invoke<Invoice[]>('list_invoices', { token, limit: 100, offset: 0 }))
      if (permissions.includes('payments.read')) {
        setPayments(await invoke<Payment[]>('list_payments', { token, limit: 100, offset: 0 }))
        setBankTransactions(await invoke<BankTransaction[]>('list_unreconciled_bank_transactions', { token, limit: 200, offset: 0 }))
        setReconciliations(await invoke<BankReconciliation[]>('list_bank_reconciliations', { token, limit: 50, offset: 0 }))
      }
      if (permissions.includes('customers.read')) setCustomers(await invoke<Customer[]>('list_customers', { token, includeArchived: false, limit: 100, offset: 0 }))
    } catch { setError(t('finance.error')) }
  }, [token, permissions, t])
  useEffect(() => { void Promise.resolve().then(load) }, [load])

  async function chooseInvoice(id: string) {
    setInvoiceId(id); setLineId(''); setLines([])
    if (token && id) {
      try { setLines(await invoke<InvoiceLine[]>('list_invoice_lines', { token, invoiceId: id })) }
      catch { setError(t('finance.error')) }
    }
  }
  async function submitCredit(event: FormEvent) {
    event.preventDefault()
    const line = lines.find(value => value.id === lineId)
    const qty = Number(quantity)
    if (!token || !line || !Number.isSafeInteger(qty) || qty <= 0 || qty > line.available_return_quantity) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError(''); setMessage('')
    try {
      await invoke('create_credit_note', { token, input: { credit_note_number: creditNumber, invoice_id: invoiceId, reason: creditReason, restock, lines: [{ invoice_line_id: line.id, quantity: qty }] } })
      setMessage(t('finance.creditNotePosted')); setCreditNumber(''); setCreditReason(''); setQuantity('1'); await chooseInvoice(invoiceId); await load()
    } catch { setError(t('finance.creditNoteFailed')) } finally { setBusy(false) }
  }
  async function submitRefund(event: FormEvent) {
    event.preventDefault()
    const payment = payments.find(value => value.id === refundPaymentId)
    const amount = parseMinorUnits(refundAmount)
    if (!token || !payment || amount === null || amount <= 0 || amount > payment.refundable_base_minor) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError(''); setMessage('')
    try {
      await invoke('record_payment_refund', { token, input: { refund_number: refundNumber, payment_id: payment.id, amount_base_minor: amount, method: refundMethod, reason: refundReason } })
      setMessage(t('finance.refundPosted')); setRefundNumber(''); setRefundAmount(''); setRefundReason(''); await load()
    } catch { setError(t('finance.refundFailed')) } finally { setBusy(false) }
  }
  async function submitAllocation(event: FormEvent) {
    event.preventDefault()
    const payment = payments.find(value => value.id === allocationPaymentId)
    const amount = parseMinorUnits(allocationAmount)
    if (!token || !payment || !allocationInvoiceId || amount === null || amount <= 0 || amount > payment.unallocated_base_minor) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError(''); setMessage('')
    try {
      await invoke('allocate_customer_credit', { token, input: { payment_id: payment.id, invoice_id: allocationInvoiceId, amount_base_minor: amount } })
      setMessage(t('finance.creditAllocated')); setAllocationAmount(''); await load()
    } catch { setError(t('finance.allocationFailed')) } finally { setBusy(false) }
  }
  async function submitAdvance(event: FormEvent) {
    event.preventDefault()
    const amount = parseMinorUnits(advanceAmount)
    if (!token || !advanceCustomerId || amount === null || amount <= 0) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError(''); setMessage('')
    try {
      await invoke('record_payment', { token, input: { operation_uuid: crypto.randomUUID(), payment_number: `ADV-${crypto.randomUUID()}`, customer_id: advanceCustomerId, currency_code: 'DZD', amount_minor: amount, method: advanceMethod, reference_text: null, allocations: [] } })
      setMessage(t('finance.advancePosted')); setAdvanceAmount(''); await load()
    } catch { setError(t('finance.paymentFailed')) } finally { setBusy(false) }
  }
  async function submitReconciliation(event: FormEvent) {
    event.preventDefault()
    const opening = parseMinorUnits(statementOpening)
    const closing = parseMinorUnits(statementClosing)
    if (!token || !reconciliationNumber.trim() || !periodStart || !periodEnd || opening === null || closing === null || opening < 0 || closing < 0 || selectedBankTxIds.length === 0) { setError(t('finance.invalidAmount')); return }
    const start = new Date(periodStart); const end = new Date(periodEnd)
    if (!Number.isFinite(start.getTime()) || !Number.isFinite(end.getTime()) || start >= end) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError(''); setMessage('')
    try {
      await invoke('create_bank_reconciliation', { token, input: { reconciliation_number: reconciliationNumber, period_start_utc: start.toISOString(), period_end_utc: end.toISOString(), statement_opening_minor: opening, statement_closing_minor: closing, bank_transaction_ids: selectedBankTxIds } })
      setMessage(t('finance.reconciliationPosted')); setReconciliationNumber(''); setStatementOpening(''); setStatementClosing(''); setSelectedBankTxIds([]); await load()
    } catch { setError(t('finance.reconciliationFailed')) } finally { setBusy(false) }
  }

  async function submitFx(event: FormEvent) {
    event.preventDefault()
    const amount = parseMinorUnits(fxRate)
    if (!token || amount === null || amount <= 0) { setError(t('finance.invalidAmount')); return }
    setBusy(true); setError(''); setMessage('')
    try {
      await invoke('create_fx_rate', { token, input: { currency_code: fxCurrency, effective_at_utc: new Date().toISOString(), rate_micros: amount * 10000, source_note: fxNote || null } })
      setMessage(t('finance.fxRateSaved')); setFxRate(''); setFxNote('')
    } catch { setError(t('finance.fxRateFailed')) } finally { setBusy(false) }
  }

  if (!isTauri()) return null
  return <div className="space-y-5">
    {error && <p role="alert" className="rounded-xl border border-red-300 bg-red-50 p-3 text-sm text-red-700">{error}</p>}
    {message && <p role="status" className="rounded-xl border p-3 text-sm" style={{ borderColor: theme.primary, color: theme.primary }}>{message}</p>}
    {can('sales.return') && <form onSubmit={submitCredit} className="rounded-2xl border p-4 space-y-3" style={card}>
      <h2 className="font-semibold">{t('finance.creditNotes')}</h2>
      <div className="grid gap-3 md:grid-cols-2">
        <select required value={invoiceId} onChange={e=>void chooseInvoice(e.target.value)} className="rounded-lg border px-3 py-2" style={card}><option value="">{t('finance.selectInvoice')}</option>{invoices.map(v=><option key={v.id} value={v.id}>{v.invoice_number} · {fmt(v.balance_base_minor)}</option>)}</select>
        <select required value={lineId} onChange={e=>setLineId(e.target.value)} className="rounded-lg border px-3 py-2" style={card}><option value="">{t('finance.selectInvoiceLine')}</option>{lines.filter(v=>v.available_return_quantity>0).map(v=><option key={v.id} value={v.id}>{v.name_snapshot} · {v.available_return_quantity}</option>)}</select>
        <input required value={creditNumber} onChange={e=>setCreditNumber(e.target.value)} placeholder={t('finance.creditNoteNumber')} className="rounded-lg border px-3 py-2" style={card}/>
        <input required type="number" min="1" value={quantity} onChange={e=>setQuantity(e.target.value)} placeholder={t('finance.returnQuantity')} className="rounded-lg border px-3 py-2" style={card}/>
        <input required value={creditReason} onChange={e=>setCreditReason(e.target.value)} placeholder={t('finance.returnReason')} className="rounded-lg border px-3 py-2" style={card}/>
        <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={restock} onChange={e=>setRestock(e.target.checked)}/>{t('finance.restockReturned')}</label>
      </div>
      <button disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={button}>{t('finance.postCreditNote')}</button>
    </form>}
    {can('payments.manage') && <form onSubmit={submitRefund} className="rounded-2xl border p-4 space-y-3" style={card}>
      <h2 className="font-semibold">{t('finance.refunds')}</h2>
      <div className="grid gap-3 md:grid-cols-2">
        <select required value={refundPaymentId} onChange={e=>setRefundPaymentId(e.target.value)} className="rounded-lg border px-3 py-2" style={card}><option value="">{t('finance.selectPayment')}</option>{payments.filter(v=>v.refundable_base_minor>0).map(v=><option key={v.id} value={v.id}>{v.payment_number} · {fmt(v.refundable_base_minor)}</option>)}</select>
        <input required value={refundNumber} onChange={e=>setRefundNumber(e.target.value)} placeholder={t('finance.refundNumber')} className="rounded-lg border px-3 py-2" style={card}/>
        <input required value={refundAmount} onChange={e=>setRefundAmount(e.target.value)} inputMode="decimal" placeholder={t('finance.refundAmount')} className="rounded-lg border px-3 py-2" style={card}/>
        <select value={refundMethod} onChange={e=>setRefundMethod(e.target.value)} className="rounded-lg border px-3 py-2" style={card}><option value="bank_transfer">{t('finance.bankTransfer')}</option><option value="cash">{t('finance.cash')}</option><option value="card">{t('finance.card')}</option><option value="mobile">{t('finance.mobile')}</option><option value="other">{t('finance.other')}</option></select>
        <input required value={refundReason} onChange={e=>setRefundReason(e.target.value)} placeholder={t('finance.returnReason')} className="rounded-lg border px-3 py-2" style={card}/>
      </div>
      <button disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={button}>{t('finance.postRefund')}</button>
    </form>}
    {can('payments.manage') && <form onSubmit={submitAllocation} className="rounded-2xl border p-4 space-y-3" style={card}>
      <h2 className="font-semibold">{t('finance.allocateCustomerCredit')}</h2>
      <div className="grid gap-3 md:grid-cols-3">
        <select required value={allocationPaymentId} onChange={e=>setAllocationPaymentId(e.target.value)} className="rounded-lg border px-3 py-2" style={card}><option value="">{t('finance.selectPayment')}</option>{payments.filter(v=>v.unallocated_base_minor>0).map(v=><option key={v.id} value={v.id}>{v.payment_number} · {fmt(v.unallocated_base_minor)}</option>)}</select>
        <select required value={allocationInvoiceId} onChange={e=>setAllocationInvoiceId(e.target.value)} className="rounded-lg border px-3 py-2" style={card}><option value="">{t('finance.selectInvoice')}</option>{invoices.filter(v=>v.balance_base_minor>0).map(v=><option key={v.id} value={v.id}>{v.invoice_number} · {fmt(v.balance_base_minor)}</option>)}</select>
        <input required value={allocationAmount} onChange={e=>setAllocationAmount(e.target.value)} inputMode="decimal" placeholder={t('finance.amount')} className="rounded-lg border px-3 py-2" style={card}/>
      </div>
      <button disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={button}>{t('finance.allocateCredit')}</button>
    </form>}
    {can('payments.manage') && can('customers.read') && <form onSubmit={submitAdvance} className="rounded-2xl border p-4 space-y-3" style={card}>
      <h2 className="font-semibold">{t('finance.customerAdvance')}</h2>
      <div className="grid gap-3 md:grid-cols-3">
        <select required value={advanceCustomerId} onChange={e=>setAdvanceCustomerId(e.target.value)} className="rounded-lg border px-3 py-2" style={card}><option value="">{t('finance.customer')}</option>{customers.map(v=><option key={v.id} value={v.id}>{v.full_name} · {v.phone??''}</option>)}</select>
        <input required value={advanceAmount} onChange={e=>setAdvanceAmount(e.target.value)} inputMode="decimal" placeholder={t('finance.amount')} className="rounded-lg border px-3 py-2" style={card}/>
        <select value={advanceMethod} onChange={e=>setAdvanceMethod(e.target.value)} className="rounded-lg border px-3 py-2" style={card}><option value="bank_transfer">{t('finance.bankTransfer')}</option><option value="cash">{t('finance.cash')}</option><option value="card">{t('finance.card')}</option><option value="mobile">{t('finance.mobile')}</option><option value="other">{t('finance.other')}</option></select>
      </div>
      <button disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={button}>{t('finance.recordAdvance')}</button>
    </form>}
    {can('payments.manage') && <section className="rounded-2xl border p-4 space-y-3" style={card}>
      <h2 className="font-semibold">{t('finance.bankReconciliation')}</h2>
      <form onSubmit={submitReconciliation} className="space-y-3">
        <div className="grid gap-3 md:grid-cols-2">
          <input required value={reconciliationNumber} onChange={e=>setReconciliationNumber(e.target.value)} placeholder={t('finance.reconciliationNumber')} className="rounded-lg border px-3 py-2" style={card}/>
          <input required type="datetime-local" value={periodStart} onChange={e=>setPeriodStart(e.target.value)} className="rounded-lg border px-3 py-2" style={card}/>
          <input required type="datetime-local" value={periodEnd} onChange={e=>setPeriodEnd(e.target.value)} className="rounded-lg border px-3 py-2" style={card}/>
          <input required value={statementOpening} onChange={e=>setStatementOpening(e.target.value)} inputMode="decimal" placeholder={t('finance.statementOpening')} className="rounded-lg border px-3 py-2" style={card}/>
          <input required value={statementClosing} onChange={e=>setStatementClosing(e.target.value)} inputMode="decimal" placeholder={t('finance.statementClosing')} className="rounded-lg border px-3 py-2" style={card}/>
        </div>
        <div><p className="mb-2 text-sm font-medium">{t('finance.bankTransactions')}</p>
          {bankTransactions.length===0 ? <p className="text-sm" style={{color:colors.muted}}>{t('finance.noBankTransactions')}</p> : <div className="max-h-64 space-y-2 overflow-y-auto rounded-lg border p-3" style={{borderColor:colors.border}}>
            {bankTransactions.map(tx=><label key={tx.id} className="flex items-center justify-between gap-3 text-sm"><span className="flex min-w-0 items-center gap-2"><input type="checkbox" checked={selectedBankTxIds.includes(tx.id)} onChange={e=>setSelectedBankTxIds(ids=>e.target.checked?[...ids,tx.id]:ids.filter(id=>id!==tx.id))}/><span className="truncate">{tx.transaction_number} · {tx.description}</span></span><strong className="shrink-0">{tx.direction==='in'?'+':'−'}{fmt(tx.amount_minor)}</strong></label>)}
          </div>}
        </div>
        <button disabled={busy||selectedBankTxIds.length===0} className="rounded-lg px-4 py-2 text-sm" style={button}>{t('finance.reconcile')}</button>
      </form>
      <div><p className="mb-2 text-sm font-medium">{t('finance.reconciliationHistory')}</p>{reconciliations.slice(0,10).map(item=><div key={item.id} className="flex justify-between gap-3 border-t py-2 text-sm" style={{borderColor:colors.border}}><span>{item.reconciliation_number}</span><span>{fmt(item.statement_closing_minor)}</span></div>)}</div>
    </section>}
    {can('fx.manage') && <form onSubmit={submitFx} className="rounded-2xl border p-4 space-y-3" style={card}>
      <h2 className="font-semibold">{t('finance.exchangeRates')}</h2>
      <div className="grid gap-3 md:grid-cols-3">
        <select value={fxCurrency} onChange={e=>setFxCurrency(e.target.value as 'EUR'|'USD')} className="rounded-lg border px-3 py-2" style={card}><option value="EUR">EUR</option><option value="USD">USD</option></select>
        <input required value={fxRate} onChange={e=>setFxRate(e.target.value)} inputMode="decimal" placeholder={t('finance.rateDzd')} className="rounded-lg border px-3 py-2" style={card}/>
        <input value={fxNote} onChange={e=>setFxNote(e.target.value)} placeholder={t('finance.rateSource')} className="rounded-lg border px-3 py-2" style={card}/>
      </div>
      <button disabled={busy} className="rounded-lg px-4 py-2 text-sm" style={button}>{t('finance.saveRate')}</button>
    </form>}
  </div>
}
