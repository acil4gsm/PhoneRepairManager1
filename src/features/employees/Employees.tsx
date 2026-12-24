import { useCallback, useEffect, useState } from 'react'
import type { FormEvent } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import type { ThemeColors } from '../../app/config/theme'
import type { TranslationKey } from '../../app/i18n'

interface Employee {
  id: string
  username: string
  display_name: string
  is_active: boolean
  is_super_admin: boolean
  last_login_at_utc: string | null
  created_at_utc: string
  version: number
  roles: string[]
}

interface Props {
  token: string | null
  canRead: boolean
  canManage: boolean
  canManageRoles: boolean
  colors: ThemeColors
  t: (key: TranslationKey) => string
}

const roleCodes = ["manager","technician","salesperson","cashier","inventory_clerk","viewer","administrator"]

export default function Employees({ token, canRead, canManage, canManageRoles, colors, t }: Props) {
  const [employees, setEmployees] = useState<Employee[]>([])
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const [username, setUsername] = useState('')
  const [displayName, setDisplayName] = useState('')
  const [password, setPassword] = useState('')
  const [role, setRole] = useState('technician')
  const [saving, setSaving] = useState(false)
  const [resetTarget, setResetTarget] = useState<Employee | null>(null)
  const [newPassword, setNewPassword] = useState('')

  const refresh = useCallback(async () => {
    if (!token || !isTauri()) return
    try {
      const result = await invoke<Employee[]>('list_employees', { token, limit: 100, offset: 0 })
      setEmployees(result)
    } catch {
      setError(t('employees.error'))
    }
  }, [token, t])

  useEffect(() => {
    if (!token || !isTauri()) return
    let active = true
    void invoke<Employee[]>('list_employees', { token, limit: 100, offset: 0 })
      .then(result => {
        if (active) setEmployees(result)
      })
      .catch(() => {
        if (active) setError(t('employees.error'))
      })
    return () => { active = false }
  }, [token, t])

  async function handleRefresh() {
    setLoading(true)
    await refresh()
    setLoading(false)
  }

  async function createEmployee(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!token || !canManage || !canManageRoles) return
    setSaving(true)
    setError('')
    try {
      await invoke('create_employee', { token, username, displayName, password, roleCode: role })
      setUsername('')
      setDisplayName('')
      setPassword('')
      setRole('technician')
      await refresh()
    } catch {
      setError(t('employees.error'))
    } finally {
      setSaving(false)
    }
  }

  async function toggleActive(employee: Employee) {
    if (!token || !canManage || employee.is_super_admin) return
    setError('')
    try {
      await invoke('set_employee_active', {
        token, employeeId: employee.id, active: !employee.is_active,
        expectedVersion: employee.version,
      })
      await refresh()
    } catch {
      setError(t('employees.error'))
    }
  }

  async function changeRole(employee: Employee, nextRoles: string[]) {
    if (!token || !canManageRoles || employee.is_super_admin) return
    setError('')
    try {
      await invoke('set_employee_roles', {
        token, employeeId: employee.id, roleCodes: nextRoles,
        expectedVersion: employee.version,
      })
      await refresh()
    } catch {
      setError(t('employees.error'))
    }
  }

  async function resetPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!token || !canManage || !resetTarget) return
    setSaving(true)
    setError('')
    try {
      await invoke('reset_employee_password', {
        token, employeeId: resetTarget.id, newPassword,
        expectedVersion: resetTarget.version,
      })
      setResetTarget(null)
      setNewPassword('')
      await refresh()
    } catch {
      setError(t('employees.error'))
    } finally {
      setSaving(false)
    }
  }

  if (!canRead) {
    return <section className="rounded-2xl border p-6" style={{ background: colors.surface, borderColor: colors.border }}>{t('employees.noAccess')}</section>
  }

  const inputClass = 'min-w-0 rounded-xl border px-3 py-2.5 text-sm outline-none'
  return (
    <section className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold">{t('page.employees')}</h2>
          <p className="mt-1 text-sm" style={{ color: colors.muted }}>{t('employees.description')}</p>
        </div>
        <button type="button" onClick={() => void handleRefresh()} disabled={loading} className="rounded-xl border px-4 py-2 text-sm font-semibold" style={{ borderColor: colors.border }}>{t('employees.refresh')}</button>
      </div>

      {error && <p role="alert" className="rounded-xl border border-red-300 bg-red-50 p-3 text-sm text-red-800">{error}</p>}

      {canManage && canManageRoles && (
        <form onSubmit={createEmployee} className="grid gap-3 rounded-2xl border p-5 sm:grid-cols-2 lg:grid-cols-5" style={{ background: colors.surface, borderColor: colors.border }}>
          <h3 className="font-semibold sm:col-span-2 lg:col-span-5">{t('employees.add')}</h3>
          <input className={inputClass} style={{ background: colors.page, borderColor: colors.border, color: colors.text }} value={username} onChange={e => setUsername(e.target.value)} placeholder={t('employees.username')} minLength={3} maxLength={64} required />
          <input className={inputClass} style={{ background: colors.page, borderColor: colors.border, color: colors.text }} value={displayName} onChange={e => setDisplayName(e.target.value)} placeholder={t('employees.displayName')} maxLength={120} required />
          <input className={inputClass} style={{ background: colors.page, borderColor: colors.border, color: colors.text }} value={password} onChange={e => setPassword(e.target.value)} placeholder={t('employees.password')} type="password" minLength={12} maxLength={1024} required />
          <select className={inputClass} style={{ background: colors.page, borderColor: colors.border, color: colors.text }} value={role} onChange={e => setRole(e.target.value)}>
            {roleCodes.filter(code => code !== 'administrator').map(code => <option key={code} value={code}>{t('employees.role.' + code as TranslationKey)}</option>)}
          </select>
          <button type="submit" disabled={saving} className="rounded-xl px-4 py-2.5 text-sm font-semibold text-white disabled:opacity-50" style={{ background: '#2563eb' }}>{t('employees.create')}</button>
        </form>
      )}

      <div className="overflow-x-auto rounded-2xl border" style={{ background: colors.surface, borderColor: colors.border }}>
        <table className="w-full min-w-[760px] text-start text-sm">
          <thead style={{ background: colors.surfaceAlt, color: colors.muted }}>
            <tr><th className="p-4 text-start">{t('employees.username')}</th><th className="p-4 text-start">{t('employees.displayName')}</th><th className="p-4 text-start">{t('employees.role')}</th><th className="p-4 text-start">{t('employees.status')}</th><th className="p-4 text-start">{t('employees.actions')}</th></tr>
          </thead>
          <tbody>
            {employees.map(employee => (
              <tr key={employee.id} className="border-t" style={{ borderColor: colors.border }}>
                <td className="p-4 font-medium">{employee.username}{employee.is_super_admin ? ' · Super Admin' : ''}</td>
                <td className="p-4">{employee.display_name}</td>
                <td className="p-4">
                  {canManageRoles && !employee.is_super_admin ? (
                    <select multiple className={inputClass + ' min-h-20'} style={{ background: colors.page, borderColor: colors.border, color: colors.text }} value={employee.roles} onChange={e => { const selected = Array.from(e.target.selectedOptions, option => option.value); if (selected.length) void changeRole(employee, selected) }}>
                      {roleCodes.filter(code => code !== 'administrator').map(code => <option key={code} value={code}>{t('employees.role.' + code as TranslationKey)}</option>)}
                    </select>
                  ) : employee.roles.map(code => t(('employees.role.' + code) as TranslationKey)).join(', ')}
                </td>
                <td className="p-4">{employee.is_active ? t('employees.active') : t('employees.inactive')}</td>
                <td className="p-4">
                  {!employee.is_super_admin && <div className="flex flex-wrap gap-2">
                    {canManage && <button type="button" onClick={() => void toggleActive(employee)} className="rounded-lg border px-3 py-1.5 text-xs" style={{ borderColor: colors.border }}>{employee.is_active ? t('employees.deactivate') : t('employees.activate')}</button>}
                    {canManage && <button type="button" onClick={() => { setResetTarget(employee); setNewPassword('') }} className="rounded-lg border px-3 py-1.5 text-xs" style={{ borderColor: colors.border }}>{t('employees.resetPassword')}</button>}
                  </div>}
                </td>
              </tr>
            ))}
            {!loading && employees.length === 0 && <tr><td colSpan={5} className="p-8 text-center" style={{ color: colors.muted }}>{t('common.noResults')}</td></tr>}
          </tbody>
        </table>
      </div>

      {resetTarget && (
        <form onSubmit={resetPassword} className="flex flex-wrap items-end gap-3 rounded-2xl border p-5" style={{ background: colors.surface, borderColor: colors.border }}>
          <div className="min-w-[220px] flex-1"><label className="mb-1 block text-sm font-medium">{t('employees.resetPassword')}: {resetTarget.username}</label><input className={inputClass + ' w-full'} style={{ background: colors.page, borderColor: colors.border, color: colors.text }} type="password" value={newPassword} onChange={e => setNewPassword(e.target.value)} minLength={12} maxLength={1024} required placeholder={t('employees.newPassword')} /></div>
          <button type="submit" disabled={saving} className="rounded-xl px-4 py-2.5 text-sm font-semibold text-white" style={{ background: '#2563eb' }}>{t('employees.savePassword')}</button>
          <button type="button" onClick={() => setResetTarget(null)} className="rounded-xl border px-4 py-2.5 text-sm" style={{ borderColor: colors.border }}>{t('common.cancel')}</button>
        </form>
      )}
    </section>
  )
}
