import { useCallback, useEffect, useState } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import type { ThemeColors } from '../../app/config/theme'
import type { TranslationKey } from '../../app/i18n'

interface AuditEvent {
  id: string
  occurred_at_utc: string
  actor_display_name: string | null
  action_code: string
  entity_type: string | null
  entity_id: string | null
  result: 'success' | 'denied' | 'failure'
  reason_code: string | null
}

interface Props {
  token: string | null
  canRead: boolean
  colors: ThemeColors
  t: (key: TranslationKey) => string
}

const PAGE_SIZE = 50

export default function AuditLog({ token, canRead, colors, t }: Props) {
  const [events, setEvents] = useState<AuditEvent[]>([])
  const [offset, setOffset] = useState(0)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')

  const refresh = useCallback(async (nextOffset: number) => {
    if (!token || !isTauri()) return
    setLoading(true)
    setError('')
    try {
      const result = await invoke<AuditEvent[]>('list_audit_events', {
        token,
        limit: PAGE_SIZE,
        offset: nextOffset,
      })
      setEvents(result)
      setOffset(nextOffset)
    } catch {
      setError(t('audit.error'))
    } finally {
      setLoading(false)
    }
  }, [token, t])

  useEffect(() => {
    if (canRead && token && isTauri()) {
      queueMicrotask(() => { void refresh(0) })
    }
  }, [canRead, token, refresh])

  if (!canRead) {
    return <section className="rounded-2xl border p-6" style={{ background: colors.surface, borderColor: colors.border }}>{t('audit.noAccess')}</section>
  }

  if (!isTauri()) {
    return <section className="rounded-2xl border p-6" style={{ background: colors.surface, borderColor: colors.border }}>{t('audit.desktopOnly')}</section>
  }

  const resultLabel = (result: AuditEvent['result']) => t(`audit.result.${result}` as TranslationKey)

  return (
    <section className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold">{t('page.auditLog')}</h2>
          <p className="mt-1 text-sm" style={{ color: colors.muted }}>{t('audit.description')}</p>
        </div>
        <button type="button" onClick={() => void refresh(offset)} disabled={loading} className="rounded-xl border px-4 py-2 text-sm font-semibold disabled:opacity-50" style={{ borderColor: colors.border }}>
          {loading ? t('common.loading') : t('audit.refresh')}
        </button>
      </div>

      {error && <p role="alert" className="rounded-xl border border-red-300 bg-red-50 p-3 text-sm text-red-800">{error}</p>}

      <div className="overflow-x-auto rounded-2xl border" style={{ background: colors.surface, borderColor: colors.border }}>
        <table className="w-full min-w-[850px] text-start text-sm">
          <thead style={{ background: colors.surfaceAlt, color: colors.muted }}>
            <tr>
              <th className="p-4 text-start">{t('audit.time')}</th>
              <th className="p-4 text-start">{t('audit.actor')}</th>
              <th className="p-4 text-start">{t('audit.action')}</th>
              <th className="p-4 text-start">{t('audit.entity')}</th>
              <th className="p-4 text-start">{t('audit.result')}</th>
              <th className="p-4 text-start">{t('audit.reason')}</th>
            </tr>
          </thead>
          <tbody>
            {events.map(event => (
              <tr key={event.id} className="border-t" style={{ borderColor: colors.border }}>
                <td className="p-4 whitespace-nowrap" dir="ltr">{event.occurred_at_utc}</td>
                <td className="p-4">{event.actor_display_name ?? t('audit.systemActor')}</td>
                <td className="p-4 font-medium">{event.action_code}</td>
                <td className="p-4">{[event.entity_type, event.entity_id].filter(Boolean).join(' · ') || '—'}</td>
                <td className="p-4">{resultLabel(event.result)}</td>
                <td className="p-4">{event.reason_code ?? '—'}</td>
              </tr>
            ))}
            {!loading && events.length === 0 && (
              <tr><td colSpan={6} className="p-8 text-center" style={{ color: colors.muted }}>{t('audit.empty')}</td></tr>
            )}
          </tbody>
        </table>
      </div>

      <div className="flex items-center justify-between gap-3">
        <button type="button" onClick={() => void refresh(Math.max(0, offset - PAGE_SIZE))} disabled={loading || offset === 0} className="rounded-xl border px-4 py-2 text-sm disabled:opacity-40" style={{ borderColor: colors.border }}>{t('audit.previous')}</button>
        <span className="text-xs" style={{ color: colors.muted }}>{t('audit.page')} {Math.floor(offset / PAGE_SIZE) + 1}</span>
        <button type="button" onClick={() => void refresh(offset + PAGE_SIZE)} disabled={loading || events.length < PAGE_SIZE} className="rounded-xl border px-4 py-2 text-sm disabled:opacity-40" style={{ borderColor: colors.border }}>{t('audit.next')}</button>
      </div>
    </section>
  )
}
