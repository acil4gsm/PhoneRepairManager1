import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { Check, Plus, RefreshCw, Truck, X } from 'lucide-react'
import type { ThemeColors, ThemeConfig } from '../../app/config/theme'
import type { Language, TranslationKey } from '../../app/i18n'
import { formatMinorUnits, parseMinorUnits } from '../inventory/money'

interface Supplier {
  id: string; supplier_code: string; name: string; phone: string | null; email: string | null
  address: string | null; notes: string | null; is_active: boolean; version: number
}
interface InventoryItem { id: string; sku: string; name: string; quantity_on_hand: number; cost_minor: number; is_active: boolean }
interface OrderLine {
  id: string; inventory_item_id: string; sku_snapshot: string; name_snapshot: string
  ordered_quantity: number; received_quantity: number; unit_cost_minor: number; version: number
}
interface PurchaseOrder {
  id: string; po_number: string; supplier_id: string; supplier_name: string; status: string
  notes: string | null; version: number; lines: OrderLine[]
}
interface ReceiptLine {
  id: string; purchase_order_line_id: string; sku_snapshot: string; name_snapshot: string
  received_quantity: number; unit_cost_minor: number
}
interface PurchaseReceipt {
  id: string; receipt_number: string; purchase_order_id: string; status: string
  received_at_utc: string | null; notes: string | null; version: number; lines: ReceiptLine[]
}
interface SupplierReturn { id: string; return_number: string; supplier_id: string; supplier_name: string; status: string; notes: string | null; version: number; lines: { id: string; inventory_item_id: string; sku_snapshot: string; name_snapshot: string; returned_quantity: number; unit_cost_minor: number }[] }
interface Props {
  token: string | null; canRead: boolean; canManage: boolean; language: Language
  theme: ThemeConfig; colors: ThemeColors; t: (key: TranslationKey) => string
}
interface DraftLine { inventory_item_id: string; ordered_quantity: string; unit_cost: string }

export default function Suppliers({ token, canRead, canManage, language, theme, colors, t }: Props) {
  const [suppliers, setSuppliers] = useState<Supplier[]>([])
  const [supplierSearch, setSupplierSearch] = useState('')
  const [items, setItems] = useState<InventoryItem[]>([])
  const [orders, setOrders] = useState<PurchaseOrder[]>([])
  const [receipts, setReceipts] = useState<PurchaseReceipt[]>([])
  const [supplierReturns, setSupplierReturns] = useState<SupplierReturn[]>([])
  const [editingReturn, setEditingReturn] = useState<SupplierReturn | null>(null)
  const [returnNumber, setReturnNumber] = useState('')
  const [returnSupplierId, setReturnSupplierId] = useState('')
  const [returnItemId, setReturnItemId] = useState('')
  const [returnQuantity, setReturnQuantity] = useState('1')
  const [returnCost, setReturnCost] = useState('')
  const [selectedOrder, setSelectedOrder] = useState<PurchaseOrder | null>(null)
  const loadGeneration = useRef(0)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [supplierCode, setSupplierCode] = useState('')
  const [supplierName, setSupplierName] = useState('')
  const [supplierPhone, setSupplierPhone] = useState('')
  const [supplierEmail, setSupplierEmail] = useState('')
  const [editingSupplier, setEditingSupplier] = useState<Supplier | null>(null)
  const [editingOrder, setEditingOrder] = useState<PurchaseOrder | null>(null)
  const [poNumber, setPoNumber] = useState('')
  const [poSupplierId, setPoSupplierId] = useState('')
  const [poLines, setPoLines] = useState<DraftLine[]>([{ inventory_item_id: '', ordered_quantity: '1', unit_cost: '' }])
  const [editingReceipt, setEditingReceipt] = useState<PurchaseReceipt | null>(null)
  const [receiptNumber, setReceiptNumber] = useState('')
  const [receiptQuantities, setReceiptQuantities] = useState<Record<string, string>>({})
  const [receiptCosts, setReceiptCosts] = useState<Record<string, string>>({})

  const refresh = useCallback(async () => {
    if (!token || !canRead || !isTauri()) return
    const generation = ++loadGeneration.current
    try {
      const [supplierRows, itemRows, orderRows, returnRows] = await Promise.all([
        invoke<Supplier[]>('list_suppliers', { token, search: supplierSearch.trim() || null, includeInactive: false, limit: 100, offset: 0 }),
        invoke<InventoryItem[]>('list_inventory_items', { token, search: null, category: null, lowStockOnly: false, includeInactive: false, limit: 100, offset: 0 }),
        invoke<PurchaseOrder[]>('list_purchase_orders', { token, status: null, limit: 100, offset: 0 }),
        invoke<SupplierReturn[]>('list_supplier_returns', { token, supplierId: null, limit: 100, offset: 0 }),
      ])
      if (generation !== loadGeneration.current) return
      setError(null)
      setSuppliers(supplierRows)
      setItems(itemRows)
      setOrders(orderRows)
      setSupplierReturns(returnRows)
    } catch {
      if (generation === loadGeneration.current) setError(t('purchasing.error'))
    }
  }, [token, canRead, supplierSearch, t])

  useEffect(() => {
    let active = true
    void Promise.resolve().then(() => { if (active) void refresh() })
    return () => { active = false; loadGeneration.current += 1 }
  }, [refresh])

  function resetSupplierForm() {
    setEditingSupplier(null); setSupplierCode(''); setSupplierName(''); setSupplierPhone(''); setSupplierEmail('')
  }

  function editSupplier(supplier: Supplier) {
    setEditingSupplier(supplier); setSupplierCode(supplier.supplier_code); setSupplierName(supplier.name)
    setSupplierPhone(supplier.phone ?? ''); setSupplierEmail(supplier.email ?? '')
  }

  async function saveSupplier(event: FormEvent) {
    event.preventDefault()
    if (!token || !canManage || !supplierCode.trim() || !supplierName.trim()) return
    setBusy(true); setError(null)
    try {
      const input = {
        supplier_code: supplierCode.trim(), name: supplierName.trim(),
        phone: supplierPhone.trim() || null, email: supplierEmail.trim() || null,
        address: editingSupplier?.address ?? null, notes: editingSupplier?.notes ?? null,
      }
      if (editingSupplier) {
        await invoke('update_supplier', { token, input: { supplier_id: editingSupplier.id, expected_version: editingSupplier.version, ...input } })
      } else {
        await invoke('create_supplier', { token, input })
      }
      resetSupplierForm(); await refresh()
    } catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  async function toggleSupplier(supplier: Supplier) {
    if (!token || !canManage) return
    setBusy(true)
    try {
      await invoke('set_supplier_active', { token, supplierId: supplier.id, expectedVersion: supplier.version, active: !supplier.is_active })
      await refresh()
    } catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  function addOrderLine() {
    setPoLines(lines => [...lines, { inventory_item_id: '', ordered_quantity: '1', unit_cost: '' }])
  }

  async function createOrder(event: FormEvent) {
    event.preventDefault()
    if (!token || !canManage || !poNumber.trim() || !poSupplierId || poLines.length === 0) return
    const lines = poLines.map(line => ({
      inventory_item_id: line.inventory_item_id,
      ordered_quantity: Number(line.ordered_quantity),
      unit_cost_minor: parseMinorUnits(line.unit_cost),
    }))
    if (lines.some(line => !line.inventory_item_id || !Number.isSafeInteger(line.ordered_quantity) || line.ordered_quantity < 1 || line.unit_cost_minor === null)) {
      setError(t('purchasing.invalidInput')); return
    }
    setBusy(true); setError(null)
    try {
      const input = { po_number: poNumber.trim(), supplier_id: poSupplierId, notes: editingOrder?.notes ?? null, lines }
      if (editingOrder) {
        await invoke('update_purchase_order', { token, input: { purchase_order_id: editingOrder.id, expected_version: editingOrder.version, ...input } })
      } else {
        await invoke('create_purchase_order', { token, input })
      }
      setEditingOrder(null); setPoNumber(''); setPoSupplierId('')
      setPoLines([{ inventory_item_id: '', ordered_quantity: '1', unit_cost: '' }])
      await refresh()
    } catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  function editOrder(order: PurchaseOrder) {
    setEditingOrder(order)
    setPoNumber(order.po_number)
    setPoSupplierId(order.supplier_id)
    setPoLines(order.lines.map(line => ({
      inventory_item_id: line.inventory_item_id,
      ordered_quantity: String(line.ordered_quantity),
      unit_cost: formatMinorUnits(line.unit_cost_minor),
    })))
  }

  async function placeOrder(order: PurchaseOrder) {
    if (!token || !canManage) return
    setBusy(true)
    try { await invoke('place_purchase_order', { token, purchaseOrderId: order.id, expectedVersion: order.version }); await refresh() }
    catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  async function cancelOrder(order: PurchaseOrder) {
    if (!token || !canManage) return
    setBusy(true)
    try { await invoke('cancel_purchase_order', { token, purchaseOrderId: order.id, expectedVersion: order.version }); await refresh() }
    catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  async function openReceiving(order: PurchaseOrder) {
    setSelectedOrder(order)
    setEditingReceipt(null)
    setReceiptNumber('')
    setReceiptQuantities(Object.fromEntries(order.lines.map(line => [line.id, '0'])))
    setReceiptCosts(Object.fromEntries(order.lines.map(line => [line.id, formatMinorUnits(line.unit_cost_minor)])))
    try {
      if (token) setReceipts(await invoke<PurchaseReceipt[]>('list_purchase_receipts', { token, purchaseOrderId: order.id, limit: 100, offset: 0 }))
    } catch { setError(t('purchasing.error')) }
  }

  function editReceipt(receipt: PurchaseReceipt) {
    setEditingReceipt(receipt)
    setReceiptNumber(receipt.receipt_number)
    setReceiptQuantities(Object.fromEntries(receipt.lines.map(line => [line.purchase_order_line_id, String(line.received_quantity)])))
    setReceiptCosts(Object.fromEntries(receipt.lines.map(line => [line.purchase_order_line_id, formatMinorUnits(line.unit_cost_minor)])))
  }

  async function postReceipt(event: FormEvent) {
    event.preventDefault()
    if (!token || !selectedOrder || !canManage || !receiptNumber.trim()) return
    const lines = selectedOrder.lines.map(line => ({
      purchase_order_line_id: line.id,
      received_quantity: Number(receiptQuantities[line.id] ?? '0'),
      unit_cost_minor: parseMinorUnits(receiptCosts[line.id] ?? ''),
    })).filter(line => line.received_quantity > 0)
    if (lines.length === 0 || lines.some(line => !Number.isSafeInteger(line.received_quantity) || line.unit_cost_minor === null)) {
      setError(t('purchasing.invalidInput')); return
    }
    setBusy(true); setError(null)
    try {
      const draft = editingReceipt
        ? await invoke<PurchaseReceipt>('update_purchase_receipt', {
            token,
            input: { receipt_id: editingReceipt.id, expected_version: editingReceipt.version, notes: editingReceipt.notes, lines },
          })
        : await invoke<PurchaseReceipt>('create_purchase_receipt', {
            token, input: { receipt_number: receiptNumber.trim(), purchase_order_id: selectedOrder.id, notes: null, lines },
          })
      const posted = await invoke<PurchaseReceipt>('post_purchase_receipt', { token, receiptId: draft.id, expectedVersion: draft.version })
      setReceipts(previous => [posted, ...previous.filter(row => row.id !== posted.id)])
      setEditingReceipt(null)
      setReceiptNumber('')
      setSelectedOrder(await invoke<PurchaseOrder[]>('list_purchase_orders', { token, status: null, limit: 100, offset: 0 }).then(rows => rows.find(row => row.id === selectedOrder.id) ?? selectedOrder))
      await refresh()
    } catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  async function createReturn(event: FormEvent) {
    event.preventDefault()
    if (!token || !canManage || !returnNumber.trim() || !returnSupplierId || !returnItemId) return
    const quantity = Number(returnQuantity)
    const unitCost = parseMinorUnits(returnCost)
    if (!Number.isSafeInteger(quantity) || quantity < 1 || unitCost === null) { setError(t('purchasing.invalidInput')); return }
    setBusy(true); setError(null)
    try {
      const draft = editingReturn
        ? await invoke<SupplierReturn>('update_supplier_return', {
            token,
            input: { return_id: editingReturn.id, expected_version: editingReturn.version, notes: editingReturn.notes, lines: [{ inventory_item_id: returnItemId, returned_quantity: quantity, unit_cost_minor: unitCost }] },
          })
        : await invoke<SupplierReturn>('create_supplier_return', {
            token,
            input: { return_number: returnNumber.trim(), supplier_id: returnSupplierId, notes: null, lines: [{ inventory_item_id: returnItemId, returned_quantity: quantity, unit_cost_minor: unitCost }] },
          })
      const posted = await invoke<SupplierReturn>('post_supplier_return', { token, returnId: draft.id, expectedVersion: draft.version })
      setSupplierReturns(rows => [posted, ...rows.filter(row => row.id !== posted.id)])
      setEditingReturn(null)
      setReturnNumber(''); setReturnItemId(''); setReturnQuantity('1'); setReturnCost('')
      await refresh()
    } catch { setError(t('purchasing.error')) } finally { setBusy(false) }
  }
  async function postExistingReceipt(receipt: PurchaseReceipt) {
    if (!token || !canManage) return
    setBusy(true)
    try {
      await invoke('post_purchase_receipt', { token, receiptId: receipt.id, expectedVersion: receipt.version })
      setSelectedOrder(null)
      await refresh()
    } catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  async function cancelExistingReceipt(receipt: PurchaseReceipt) {
    if (!token || !canManage) return
    setBusy(true)
    try {
      await invoke('cancel_purchase_receipt', { token, receiptId: receipt.id, expectedVersion: receipt.version })
      if (selectedOrder) await openReceiving(selectedOrder)
    } catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  function editExistingReturn(row: SupplierReturn) {
    const line = row.lines[0]
    if (!line) return
    setEditingReturn(row)
    setReturnNumber(row.return_number)
    setReturnSupplierId(row.supplier_id)
    setReturnItemId(line.inventory_item_id)
    setReturnQuantity(String(line.returned_quantity))
    setReturnCost(formatMinorUnits(line.unit_cost_minor))
  }

  async function postExistingReturn(row: SupplierReturn) {
    if (!token || !canManage) return
    setBusy(true)
    try {
      await invoke('post_supplier_return', { token, returnId: row.id, expectedVersion: row.version })
      setEditingReturn(null)
      await refresh()
    } catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  async function cancelExistingReturn(row: SupplierReturn) {
    if (!token || !canManage) return
    setBusy(true)
    try {
      await invoke('cancel_supplier_return', { token, returnId: row.id, expectedVersion: row.version })
      if (editingReturn?.id === row.id) setEditingReturn(null)
      await refresh()
    } catch { setError(t('purchasing.error')) }
    finally { setBusy(false) }
  }

  const statusLabel = (status: string) => t(({
    draft: 'purchasing.statusDraft', ordered: 'purchasing.statusOrdered',
    partially_received: 'purchasing.statusPartial', received: 'purchasing.statusReceived',
    cancelled: 'purchasing.statusCancelled', posted: 'purchasing.statusPosted',
  } as Record<string, TranslationKey>)[status] ?? 'purchasing.statusDraft')

  if (!canRead) return <section className="rounded-2xl border p-6" style={{ background: colors.surface, borderColor: colors.border }}>{t('purchasing.permissionRequired')}</section>

  return (
    <section className="space-y-6" dir={language === 'ar' ? 'rtl' : 'ltr'}>
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <span className="rounded-xl p-3" style={{ background: theme.soft, color: theme.primary }}><Truck size={22} /></span>
          <div><h2 className="text-lg font-bold">{t('page.suppliers')}</h2><p className="text-sm" style={{ color: colors.muted }}>{t('purchasing.description')}</p></div>
        </div>
        <button type="button" onClick={() => void refresh()} disabled={busy} className="inline-flex items-center gap-2 rounded-xl border px-3 py-2 text-sm" style={{ borderColor: colors.border }}><RefreshCw size={15} />{t('purchasing.refresh')}</button>
      </header>

      {error && <p role="alert" className="rounded-xl border border-red-300 bg-red-50 p-3 text-sm text-red-700">{error}</p>}

      <div className="grid gap-5 xl:grid-cols-2">
        <section className="rounded-2xl border p-4 sm:p-5" style={{ background: colors.surface, borderColor: colors.border }}>
          <h3 className="mb-4 font-bold">{t('purchasing.suppliers')}</h3>
          {canManage && <form onSubmit={saveSupplier} className="mb-5 grid gap-3 sm:grid-cols-2">
            <input required maxLength={64} value={supplierCode} onChange={e => setSupplierCode(e.target.value)} placeholder={t('purchasing.supplierCode')} className="min-w-0 rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }} />
            <input required maxLength={160} value={supplierName} onChange={e => setSupplierName(e.target.value)} placeholder={t('purchasing.supplierName')} className="min-w-0 rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }} />
            <input maxLength={40} value={supplierPhone} onChange={e => setSupplierPhone(e.target.value)} placeholder={t('purchasing.phone')} className="min-w-0 rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }} />
            <input maxLength={254} type="email" value={supplierEmail} onChange={e => setSupplierEmail(e.target.value)} placeholder={t('purchasing.email')} className="min-w-0 rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }} />
            <div className="flex gap-2 sm:col-span-2">
              <button disabled={busy} className="inline-flex items-center gap-2 rounded-xl px-4 py-2 text-sm font-semibold text-white disabled:opacity-50" style={{ background: theme.primary }}><Check size={15} />{editingSupplier ? t('purchasing.save') : t('purchasing.addSupplier')}</button>
              {editingSupplier && <button type="button" onClick={resetSupplierForm} className="rounded-xl border px-4 py-2 text-sm" style={{ borderColor: colors.border }}>{t('common.cancel')}</button>}
            </div>
          </form>}
          <input
            type="search"
            maxLength={120}
            value={supplierSearch}
            onChange={event => setSupplierSearch(event.target.value)}
            placeholder={t('purchasing.searchSuppliers')}
            aria-label={t('purchasing.searchSuppliers')}
            className="mb-3 w-full rounded-xl border bg-transparent px-3 py-2 text-sm"
            style={{ borderColor: colors.border }}
          />
          <div className="space-y-2">
            {suppliers.length === 0 && <p className="py-4 text-sm" style={{ color: colors.muted }}>{t('purchasing.noSuppliers')}</p>}
            {suppliers.map(supplier => <div key={supplier.id} className="flex flex-wrap items-center justify-between gap-2 rounded-xl border p-3" style={{ borderColor: colors.border }}>
              <div><p className="font-semibold">{supplier.name}</p><p className="text-xs" style={{ color: colors.muted }}>{supplier.supplier_code}{supplier.phone ? ' · ' + supplier.phone : ''}</p></div>
              {canManage && <div className="flex gap-2"><button type="button" onClick={() => editSupplier(supplier)} className="rounded-lg border px-3 py-1.5 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.edit')}</button><button type="button" onClick={() => void toggleSupplier(supplier)} className="rounded-lg border px-3 py-1.5 text-xs" style={{ borderColor: colors.border }}>{t(supplier.is_active ? 'purchasing.deactivate' : 'purchasing.activate')}</button></div>}
            </div>)}
          </div>
        </section>

        <section className="rounded-2xl border p-4 sm:p-5" style={{ background: colors.surface, borderColor: colors.border }}>
          <h3 className="mb-4 font-bold">{t(editingOrder ? 'purchasing.editOrder' : 'purchasing.newOrder')}</h3>
          {canManage ? <form onSubmit={createOrder} className="grid gap-3">
            <input required maxLength={40} value={poNumber} onChange={e => setPoNumber(e.target.value)} placeholder={t('purchasing.poNumber')} className="rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }} />
            <select required value={poSupplierId} onChange={e => setPoSupplierId(e.target.value)} className="rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }}>
              <option value="">{t('purchasing.selectSupplier')}</option>{suppliers.map(s => <option key={s.id} value={s.id}>{s.name}</option>)}
            </select>
            {poLines.map((line, index) => <div key={index} className="grid gap-2 rounded-xl border p-3 sm:grid-cols-[1fr_90px_120px_auto]" style={{ borderColor: colors.border }}>
              <select required value={line.inventory_item_id} onChange={e => setPoLines(rows => rows.map((row,i) => i === index ? { ...row, inventory_item_id: e.target.value } : row))} className="min-w-0 rounded-lg border bg-transparent px-2 py-2 text-sm" style={{ borderColor: colors.border }}>
                <option value="">{t('purchasing.selectItem')}</option>{items.map(item => <option key={item.id} value={item.id}>{item.sku} — {item.name}</option>)}
              </select>
              <input required type="number" min="1" step="1" value={line.ordered_quantity} onChange={e => setPoLines(rows => rows.map((row,i) => i === index ? { ...row, ordered_quantity: e.target.value } : row))} aria-label={t('purchasing.quantity')} className="min-w-0 rounded-lg border bg-transparent px-2 py-2 text-sm" style={{ borderColor: colors.border }} />
              <input required inputMode="decimal" value={line.unit_cost} onChange={e => setPoLines(rows => rows.map((row,i) => i === index ? { ...row, unit_cost: e.target.value } : row))} placeholder={t('purchasing.unitCost')} className="min-w-0 rounded-lg border bg-transparent px-2 py-2 text-sm" style={{ borderColor: colors.border }} />
              {poLines.length > 1 && <button type="button" onClick={() => setPoLines(rows => rows.filter((_,i) => i !== index))} aria-label={t('purchasing.removeLine')} className="rounded-lg border p-2" style={{ borderColor: colors.border }}><X size={15} /></button>}
            </div>)}
            <div className="flex flex-wrap gap-2"><button type="button" onClick={addOrderLine} className="inline-flex items-center gap-2 rounded-xl border px-3 py-2 text-sm" style={{ borderColor: colors.border }}><Plus size={15} />{t('purchasing.addLine')}</button><button disabled={busy || suppliers.length === 0 || items.length === 0} className="rounded-xl px-4 py-2 text-sm font-semibold text-white disabled:opacity-50" style={{ background: theme.primary }}>{t(editingOrder ? 'purchasing.save' : 'purchasing.createOrder')}</button></div>
          </form> : <p className="text-sm" style={{ color: colors.muted }}>{t('purchasing.managePermissionRequired')}</p>}
        </section>
      </div>

      <section className="rounded-2xl border p-4 sm:p-5" style={{ background: colors.surface, borderColor: colors.border }}>
        <h3 className="mb-4 font-bold">{t('purchasing.supplierReturns')}</h3>
        {canManage && <form onSubmit={createReturn} className="mb-4 grid gap-2 sm:grid-cols-2 xl:grid-cols-5">
          <input required maxLength={40} value={returnNumber} onChange={e => setReturnNumber(e.target.value)} disabled={Boolean(editingReturn)} placeholder={t('purchasing.returnNumber')} className="rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }} />
          <select required value={returnSupplierId} onChange={e => setReturnSupplierId(e.target.value)} disabled={Boolean(editingReturn)} className="rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }}><option value="">{t('purchasing.selectSupplier')}</option>{suppliers.map(s => <option key={s.id} value={s.id}>{s.name}</option>)}</select>
          <select required value={returnItemId} onChange={e => setReturnItemId(e.target.value)} className="rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }}><option value="">{t('purchasing.selectItem')}</option>{items.map(item => <option key={item.id} value={item.id}>{item.sku} — {item.name} ({item.quantity_on_hand})</option>)}</select>
          <input required type="number" min="1" step="1" value={returnQuantity} onChange={e => setReturnQuantity(e.target.value)} aria-label={t('purchasing.quantity')} className="rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }} />
          <div className="flex gap-2"><input required inputMode="decimal" value={returnCost} onChange={e => setReturnCost(e.target.value)} placeholder={t('purchasing.unitCost')} className="min-w-0 flex-1 rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }} /><button disabled={busy} className="rounded-xl px-3 py-2 text-sm font-semibold text-white disabled:opacity-50" style={{ background: theme.primary }}>{t(editingReturn ? 'purchasing.updateAndPostReturn' : 'purchasing.postReturn')}</button></div>
        </form>}
        {supplierReturns.length === 0 ? <p className="text-sm" style={{ color: colors.muted }}>{t('purchasing.noReturns')}</p> : <div className="space-y-2">{supplierReturns.map(row => <div key={row.id} className="flex flex-wrap justify-between gap-2 rounded-xl border p-3 text-sm" style={{ borderColor: colors.border }}><span>{row.return_number} · {row.supplier_name} · {row.lines.map(line => line.sku_snapshot + ' × ' + line.returned_quantity).join(', ')}</span><span className="flex items-center gap-2">{statusLabel(row.status)}{canManage && row.status === 'draft' && <><button type="button" onClick={() => void postExistingReturn(row)} disabled={busy} className="rounded-lg border px-2 py-1 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.postDraft')}</button><button type="button" onClick={() => editExistingReturn(row)} disabled={busy} className="rounded-lg border px-2 py-1 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.editDraft')}</button><button type="button" onClick={() => void cancelExistingReturn(row)} disabled={busy} className="rounded-lg border px-2 py-1 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.cancelDraft')}</button></>}</span></div>)}</div>}
      </section>
      <section className="rounded-2xl border p-4 sm:p-5" style={{ background: colors.surface, borderColor: colors.border }}>
        <h3 className="mb-4 font-bold">{t('purchasing.orders')}</h3>
        {orders.length === 0 && <p className="py-4 text-sm" style={{ color: colors.muted }}>{t('purchasing.noOrders')}</p>}
        <div className="space-y-3">{orders.map(order => <article key={order.id} className="rounded-xl border p-4" style={{ borderColor: colors.border }}>
          <div className="flex flex-wrap items-start justify-between gap-3"><div><p className="font-bold">{order.po_number} · {order.supplier_name}</p><p className="mt-1 text-xs" style={{ color: colors.muted }}>{statusLabel(order.status)}</p></div>
            <div className="flex flex-wrap gap-2">{canManage && order.status === 'draft' && <><button type="button" onClick={() => editOrder(order)} disabled={busy} className="rounded-lg border px-3 py-1.5 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.edit')}</button><button type="button" onClick={() => void placeOrder(order)} disabled={busy} className="rounded-lg border px-3 py-1.5 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.placeOrder')}</button><button type="button" onClick={() => void cancelOrder(order)} disabled={busy} className="rounded-lg border px-3 py-1.5 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.cancelOrder')}</button></>}
              {canManage && ['ordered','partially_received'].includes(order.status) && <><button type="button" onClick={() => void openReceiving(order)} disabled={busy} className="rounded-lg px-3 py-1.5 text-xs font-semibold text-white" style={{ background: theme.primary }}>{t('purchasing.receive')}</button><button type="button" onClick={() => void cancelOrder(order)} disabled={busy} className="rounded-lg border px-3 py-1.5 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.cancelOrder')}</button></>}</div>
          </div>
          <div className="mt-3 divide-y" style={{ borderColor: colors.border }}>{order.lines.map(line => <div key={line.id} className="flex flex-wrap justify-between gap-2 py-2 text-sm"><span>{line.sku_snapshot} · {line.name_snapshot}</span><span>{line.received_quantity} / {line.ordered_quantity}</span></div>)}</div>
        </article>)}</div>
      </section>

      {selectedOrder && <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4" role="presentation">
        <section role="dialog" aria-modal="true" aria-labelledby="receiving-title" className="max-h-[90vh] w-full max-w-2xl overflow-y-auto rounded-2xl border p-5 shadow-xl" style={{ background: colors.surface, borderColor: colors.border }}>
          <div className="mb-4 flex items-center justify-between gap-3"><h3 id="receiving-title" className="font-bold">{t('purchasing.receive')} · {selectedOrder.po_number}</h3><button type="button" onClick={() => setSelectedOrder(null)} aria-label={t('common.close')}><X size={19} /></button></div>
          <form onSubmit={postReceipt} className="grid gap-3">
            <input required maxLength={40} value={receiptNumber} onChange={e => setReceiptNumber(e.target.value)} placeholder={t('purchasing.receiptNumber')} disabled={Boolean(editingReceipt)} className="rounded-xl border bg-transparent px-3 py-2 text-sm" style={{ borderColor: colors.border }} />
            {selectedOrder.lines.filter(line => line.received_quantity < line.ordered_quantity).map(line => <div key={line.id} className="grid gap-2 rounded-xl border p-3 sm:grid-cols-[1fr_100px_130px]" style={{ borderColor: colors.border }}>
              <div><p className="text-sm font-semibold">{line.sku_snapshot} · {line.name_snapshot}</p><p className="text-xs" style={{ color: colors.muted }}>{t('purchasing.remaining')}: {line.ordered_quantity - line.received_quantity}</p></div>
              <input type="number" min="0" max={line.ordered_quantity-line.received_quantity} step="1" value={receiptQuantities[line.id] ?? '0'} onChange={e => setReceiptQuantities(rows => ({ ...rows, [line.id]: e.target.value }))} aria-label={t('purchasing.receiveQuantity')} className="min-w-0 rounded-lg border bg-transparent px-2 py-2 text-sm" style={{ borderColor: colors.border }} />
              <input inputMode="decimal" value={receiptCosts[line.id] ?? ''} onChange={e => setReceiptCosts(rows => ({ ...rows, [line.id]: e.target.value }))} aria-label={t('purchasing.unitCost')} className="min-w-0 rounded-lg border bg-transparent px-2 py-2 text-sm" style={{ borderColor: colors.border }} />
            </div>)}
            <button disabled={busy} className="rounded-xl px-4 py-2 text-sm font-semibold text-white disabled:opacity-50" style={{ background: theme.primary }}>{t(editingReceipt ? 'purchasing.updateAndPostReceipt' : 'purchasing.postReceipt')}</button>
          </form>
          <div className="mt-5"><h4 className="mb-2 font-semibold">{t('purchasing.receipts')}</h4>{receipts.map(receipt => <div key={receipt.id} className="mb-2 flex flex-wrap items-center justify-between gap-2 rounded-lg border p-2 text-sm" style={{ borderColor: colors.border }}><span>{receipt.receipt_number} · {statusLabel(receipt.status)}</span>{canManage && receipt.status === 'draft' && <div className="flex gap-2"><button type="button" onClick={() => void postExistingReceipt(receipt)} disabled={busy} className="rounded-lg border px-2 py-1 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.postDraft')}</button><button type="button" onClick={() => editReceipt(receipt)} disabled={busy} className="rounded-lg border px-2 py-1 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.editDraft')}</button><button type="button" onClick={() => void cancelExistingReceipt(receipt)} disabled={busy} className="rounded-lg border px-2 py-1 text-xs" style={{ borderColor: colors.border }}>{t('purchasing.cancelDraft')}</button></div>}</div>)}</div>
        </section>
      </div>}
    </section>
  )
}
