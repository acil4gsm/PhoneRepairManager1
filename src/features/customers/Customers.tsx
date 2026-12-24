import { useCallback, useEffect, useMemo, useState, type FormEvent, type ReactNode } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { Archive, Pencil, Plus, RefreshCw, Search, Users, X } from 'lucide-react'

import { languageMetadata, type Language, type TranslationKey } from '../../app/i18n'
import type { ThemeConfig, ThemeColors } from '../../app/config/theme'

interface CustomerRecord {
  id: string
  customer_number: string
  full_name: string
  phone: string
  email: string | null
  address: string | null
  notes: string | null
  is_archived: boolean
  created_at_utc: string
  updated_at_utc: string
  version: number
}

interface CustomerForm {
  customer_number: string
  full_name: string
  phone: string
  email: string
  address: string
  notes: string
}

const emptyForm: CustomerForm = {
  customer_number: '',
  full_name: '',
  phone: '',
  email: '',
  address: '',
  notes: '',
}

interface CustomersProps {
  token: string | null
  canRead: boolean
  canWrite: boolean
  language: Language
  theme: ThemeConfig
  colors: ThemeColors
  t: (key: TranslationKey) => string
}

function errorCode(error: unknown): string {
  if (typeof error === 'object' && error !== null && 'code' in error) {
    return String((error as { code?: unknown }).code ?? '')
  }
  return ''
}

export default function Customers({
  token,
  canRead,
  canWrite,
  language,
  theme,
  colors,
  t,
}: CustomersProps) {
  const [customers, setCustomers] = useState<CustomerRecord[]>([])
  const [includeArchived, setIncludeArchived] = useState(false)
  const [offset, setOffset] = useState(0)
  const [query, setQuery] = useState('')
  const [loading, setLoading] = useState(false)
  const [saving, setSaving] = useState(false)
  const [formOpen, setFormOpen] = useState(false)
  const [editing, setEditing] = useState<CustomerRecord | null>(null)
  const [form, setForm] = useState<CustomerForm>(emptyForm)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')

  const loadCustomers = useCallback(async () => {
    if (!token || !canRead || !isTauri()) return
    setLoading(true)
    setError('')
    try {
      const result = await invoke<CustomerRecord[]>('list_customers', {
        token,
        includeArchived,
        limit: 50,
        offset,
      })
      setCustomers(result)
    } catch (requestError) {
      const code = errorCode(requestError)
      setError(code === 'permission_denied' ? t('customers.noAccess') : t('customers.requestFailed'))
    } finally {
      setLoading(false)
    }
  }, [token, canRead, includeArchived, offset, t])

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void loadCustomers()
    }, 0)
    return () => window.clearTimeout(timer)
  }, [loadCustomers])

  const filteredCustomers = useMemo(() => {
    const locale = languageMetadata[language].locale
    const normalized = query.trim().toLocaleLowerCase(locale)
    if (!normalized) return customers
    return customers.filter(customer =>
      [
        customer.customer_number,
        customer.full_name,
        customer.phone,
        customer.email ?? '',
        customer.address ?? '',
      ].some(value => value.toLocaleLowerCase(locale).includes(normalized)),
    )
  }, [customers, query, language])

  function openCreate() {
    setEditing(null)
    setForm(emptyForm)
    setError('')
    setNotice('')
    setFormOpen(true)
  }

  function openEdit(customer: CustomerRecord) {
    setEditing(customer)
    setForm({
      customer_number: customer.customer_number,
      full_name: customer.full_name,
      phone: customer.phone,
      email: customer.email ?? '',
      address: customer.address ?? '',
      notes: customer.notes ?? '',
    })
    setError('')
    setNotice('')
    setFormOpen(true)
  }

  async function saveCustomer(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!token || !canWrite) return
    setSaving(true)
    setError('')
    setNotice('')
    const input = {
      customer_number: form.customer_number.trim(),
      full_name: form.full_name.trim(),
      phone: form.phone.trim(),
      email: form.email.trim() || null,
      address: form.address.trim() || null,
      notes: form.notes.trim() || null,
    }
    try {
      if (editing) {
        await invoke<CustomerRecord>('update_customer', {
          token,
          input: {
            customer_id: editing.id,
            expected_version: editing.version,
            ...input,
          },
        })
      } else {
        await invoke<CustomerRecord>('create_customer', { token, input })
      }
      setFormOpen(false)
      setEditing(null)
      setForm(emptyForm)
      setNotice(t('customers.saveSuccess'))
      await loadCustomers()
    } catch (requestError) {
      const code = errorCode(requestError)
      setError(code === 'permission_denied' ? t('customers.noAccess') : t('customers.requestFailed'))
    } finally {
      setSaving(false)
    }
  }

  async function archiveCustomer(customer: CustomerRecord) {
    if (!token || !canWrite || !window.confirm(t('customers.archiveConfirm'))) return
    setError('')
    setNotice('')
    try {
      await invoke('archive_customer', {
        token,
        customerId: customer.id,
        expectedVersion: customer.version,
      })
      setNotice(t('customers.archiveSuccess'))
      await loadCustomers()
    } catch (requestError) {
      const code = errorCode(requestError)
      setError(code === 'permission_denied' ? t('customers.noAccess') : t('customers.requestFailed'))
    }
  }

  if (!isTauri()) {
    return <MessagePanel colors={colors} icon={<Users size={26} />} message={t('customers.desktopOnly')} />
  }

  if (!canRead) {
    return <MessagePanel colors={colors} icon={<Users size={26} />} message={t('customers.noAccess')} />
  }

  const fields: { key: keyof CustomerForm; label: TranslationKey; required?: boolean; maxLength: number }[] = [
    { key: 'customer_number', label: 'customers.number', required: true, maxLength: 32 },
    { key: 'full_name', label: 'customers.name', required: true, maxLength: 160 },
    { key: 'phone', label: 'customers.phone', required: true, maxLength: 40 },
    { key: 'email', label: 'customers.email', maxLength: 254 },
    { key: 'address', label: 'customers.address', maxLength: 500 },
    { key: 'notes', label: 'customers.notes', maxLength: 2000 },
  ]

  return (
    <section className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <p className="text-sm" style={{ color: colors.muted }}>{t('customers.description')}</p>
          <p className="mt-1 text-xs" style={{ color: colors.muted }}>
            {t('customers.pageCount')} · {customers.length}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => void loadCustomers()}
            disabled={loading}
            className="inline-flex items-center gap-2 rounded-xl border px-3 py-2.5 text-sm font-medium disabled:opacity-50"
            style={{ borderColor: colors.border, background: colors.surface, color: colors.text }}
          >
            <RefreshCw size={16} className={loading ? 'animate-spin' : ''} />
            {t('customers.refresh')}
          </button>
          {canWrite && (
            <button
              type="button"
              onClick={openCreate}
              className="inline-flex items-center gap-2 rounded-xl px-4 py-2.5 text-sm font-semibold text-white"
              style={{ background: theme.primary }}
            >
              <Plus size={17} />
              {t('customers.add')}
            </button>
          )}
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border p-4"
        style={{ background: colors.surface, borderColor: colors.border }}>
        <label className="flex min-w-[220px] flex-1 items-center gap-2 rounded-xl border px-3 py-2.5"
          style={{ borderColor: colors.border, background: colors.surfaceAlt }}>
          <Search size={17} style={{ color: colors.muted }} />
          <input
            type="search"
            value={query}
            onChange={event => setQuery(event.target.value)}
            placeholder={t('customers.search')}
            aria-label={t('customers.search')}
            className="w-full bg-transparent text-sm outline-none"
            style={{ color: colors.text }}
          />
        </label>
        <label className="flex items-center gap-2 text-sm" style={{ color: colors.text }}>
          <input
            type="checkbox"
            checked={includeArchived}
            onChange={event => {
              setIncludeArchived(event.target.checked)
              setOffset(0)
            }}
            className="h-4 w-4"
          />
          {t('customers.includeArchived')}
        </label>
      </div>

      {error && <p role="alert" className="rounded-xl border border-red-300 bg-red-50 px-4 py-3 text-sm text-red-700">{error}</p>}
      {notice && <p role="status" className="rounded-xl border px-4 py-3 text-sm" style={{ borderColor: colors.border, background: colors.surface, color: colors.text }}>{notice}</p>}

      {formOpen && (
        <form onSubmit={event => void saveCustomer(event)}
          className="rounded-2xl border p-5"
          style={{ background: colors.surface, borderColor: colors.border }}>
          <div className="mb-4 flex items-center justify-between gap-3">
            <h3 className="text-base font-bold">{t(editing ? 'customers.editTitle' : 'customers.createTitle')}</h3>
            <button type="button" onClick={() => setFormOpen(false)} aria-label={t('customers.cancel')}
              className="rounded-lg p-2 hover:opacity-70" style={{ color: colors.muted }}>
              <X size={18} />
            </button>
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            {fields.map(field => (
              <label key={field.key} className="block space-y-1.5 text-sm">
                <span className="font-medium">{t(field.label)}{field.required ? ' *' : ''}</span>
                <input
                  required={field.required}
                  maxLength={field.maxLength}
                  value={form[field.key]}
                  onChange={event => setForm(current => ({ ...current, [field.key]: event.target.value }))}
                  className="w-full rounded-xl border px-3 py-2.5 outline-none focus:ring-2"
                  style={{ color: colors.text, background: colors.surfaceAlt, borderColor: colors.border }}
                />
              </label>
            ))}
          </div>
          <div className="mt-5 flex flex-wrap justify-end gap-2">
            <button type="button" onClick={() => setFormOpen(false)}
              className="rounded-xl border px-4 py-2.5 text-sm font-medium"
              style={{ borderColor: colors.border, color: colors.text }}>
              {t('customers.cancel')}
            </button>
            <button type="submit" disabled={saving}
              className="rounded-xl px-5 py-2.5 text-sm font-semibold text-white disabled:opacity-50"
              style={{ background: theme.primary }}>
              {t('customers.save')}
            </button>
          </div>
        </form>
      )}

      <div className="overflow-hidden rounded-2xl border"
        style={{ background: colors.surface, borderColor: colors.border }}>
        <div className="overflow-x-auto">
          <table className="w-full min-w-[720px] text-start text-sm">
            <thead style={{ background: colors.surfaceAlt, color: colors.muted }}>
              <tr>
                {['customers.number', 'customers.name', 'customers.phone', 'customers.email', 'customers.status', 'customers.actions'].map(key => (
                  <th key={key} className="px-4 py-3 text-start text-xs font-semibold">{t(key as TranslationKey)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {filteredCustomers.map(customer => (
                <tr key={customer.id} className="border-t" style={{ borderColor: colors.border }}>
                  <td className="px-4 py-3 font-semibold">{customer.customer_number}</td>
                  <td className="px-4 py-3">{customer.full_name}</td>
                  <td className="px-4 py-3" dir="ltr">{customer.phone}</td>
                  <td className="px-4 py-3" style={{ color: colors.muted }}>{customer.email || '—'}</td>
                  <td className="px-4 py-3">
                    <span className="rounded-full px-2.5 py-1 text-xs"
                      style={{ background: customer.is_archived ? colors.surfaceAlt : theme.soft, color: customer.is_archived ? colors.muted : theme.primary }}>
                      {t(customer.is_archived ? 'customers.archived' : 'customers.active')}
                    </span>
                  </td>
                  <td className="px-4 py-3">
                    {canWrite && !customer.is_archived && (
                      <div className="flex items-center gap-1">
                        <button type="button" onClick={() => openEdit(customer)} title={t('customers.edit')}
                          className="rounded-lg p-2 hover:opacity-70" style={{ color: theme.primary }}>
                          <Pencil size={16} />
                        </button>
                        <button type="button" onClick={() => void archiveCustomer(customer)} title={t('customers.archive')}
                          className="rounded-lg p-2 hover:opacity-70" style={{ color: colors.muted }}>
                          <Archive size={16} />
                        </button>
                      </div>
                    )}
                  </td>
                </tr>
              ))}
              {filteredCustomers.length === 0 && (
                <tr><td colSpan={6} className="px-4 py-12 text-center" style={{ color: colors.muted }}>
                  {loading ? t('common.loading') : t('customers.empty')}
                </td></tr>
              )}
            </tbody>
          </table>
        </div>
        <div className="flex items-center justify-between border-t px-4 py-3"
          style={{ borderColor: colors.border }}>
          <button type="button" disabled={offset === 0 || loading}
            onClick={() => setOffset(value => Math.max(0, value - 50))}
            className="rounded-lg border px-3 py-2 text-xs disabled:opacity-40"
            style={{ borderColor: colors.border, color: colors.text }}>{t('customers.previous')}</button>
          <span className="text-xs" style={{ color: colors.muted }}>{Math.floor(offset / 50) + 1}</span>
          <button type="button" disabled={customers.length < 50 || loading}
            onClick={() => setOffset(value => value + 50)}
            className="rounded-lg border px-3 py-2 text-xs disabled:opacity-40"
            style={{ borderColor: colors.border, color: colors.text }}>{t('customers.next')}</button>
        </div>
      </div>
    </section>
  )
}

function MessagePanel({ colors, icon, message }: { colors: ThemeColors; icon: ReactNode; message: string }) {
  return (
    <section className="flex min-h-[320px] flex-col items-center justify-center rounded-2xl border p-8 text-center"
      style={{ background: colors.surface, borderColor: colors.border, color: colors.muted }}>
      <div className="mb-4">{icon}</div>
      <p className="max-w-lg text-sm leading-6">{message}</p>
    </section>
  )
}
