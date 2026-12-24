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

export default function FinanceAdvancedActions({ token, permissions, language, theme, colors, t }: Props) {
  const [invoices, setInvoices] = useState<Invoice[]>([])
  const [lines, setLines] = useState<InvoiceLine[]>([])
  const [payments, setPayments] = useState<Payment[]>([])
  const [customers, setCustomers] = useState<Customer[]>([])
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
      if (permissions.includes('payments.read')) setPayments(await invoke<Payment[]>('list_payments', { token, limit: 100, offset: 0 }))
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
  async function submitFx(event: FormEvent) {
    event.preventDefault()
    const amount = parseMinorUnits(fxRate)
    if (!token || amount === null || amount <= 0 || !Number.isSafeInteger(amount * 10000)) { setError(t('finance.invalidAmount')); return }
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
