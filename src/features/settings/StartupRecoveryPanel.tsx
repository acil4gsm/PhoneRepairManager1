import { useState } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { AlertCircle, ShieldCheck } from 'lucide-react'
import type { ThemeColors } from '../../app/config/theme'
import type { TranslationKey } from '../../app/i18n'

interface StartupRecoveryPanelProps {
  colors: ThemeColors
  t: (key: TranslationKey) => string
}

export default function StartupRecoveryPanel({ colors, t }: StartupRecoveryPanelProps) {
  const [path, setPath] = useState('')
  const [password, setPassword] = useState('')
  const [busy, setBusy] = useState(false)
  const [staged, setStaged] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function prepareRecovery() {
    setError(null)
    setStaged(false)
    if (!isTauri()) return
    if (password.length > 0 && (password.length < 12 || password.length > 1024)) {
      setError(t('settings.backup.passwordMinimum'))
      return
    }
    if (!path.trim() || !path.toLowerCase().endsWith('.prmbak')) {
      setError(t('settings.backup.pathHint'))
      return
    }
    if (!window.confirm(t('settings.backup.restoreConfirm'))) return

    setBusy(true)
    try {
      await invoke('stage_backup_restore', {
        token: null,
        archivePath: path.trim(),
        recoveryPassword: password,
      })
      setStaged(true)
      setPassword('')
    } catch {
      setError(t('settings.backup.operationFailed'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="mt-6 w-full max-w-xl rounded-2xl border p-5" style={{ background: colors.surface, borderColor: colors.border }}>
      <h2 className="text-base font-bold">{t('startup.recoveryTitle')}</h2>
      <p className="mt-2 text-sm leading-6" style={{ color: colors.muted }}>{t('startup.recoveryDescription')}</p>
      <div className="mt-4 grid gap-3">
        <label className="grid gap-1 text-xs font-semibold">
          {t('settings.backup.filePath')}
          <input value={path} onChange={event => setPath(event.target.value)} disabled={busy}
            placeholder={t('settings.backup.pathHint')} className="rounded-xl border bg-transparent px-3 py-2 text-sm font-normal outline-none"
            style={{ borderColor: colors.border, color: colors.text }} />
        </label>
        <label className="grid gap-1 text-xs font-semibold">
          {t('settings.backup.recoveryPassword')}
          <input type="password" autoComplete="current-password" value={password} onChange={event => setPassword(event.target.value)}
            disabled={busy} className="rounded-xl border bg-transparent px-3 py-2 text-sm font-normal outline-none"
            style={{ borderColor: colors.border, color: colors.text }} />
        </label>
      </div>
      <button type="button" onClick={() => void prepareRecovery()} disabled={busy}
        className="mt-4 rounded-xl px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
        style={{ background: colors.text }}>
        {busy ? t('common.loading') : t('startup.prepareRecovery')}
      </button>
      {error && <p role="alert" className="mt-3 flex items-center gap-2 text-sm text-red-600"><AlertCircle size={16} />{error}</p>}
      {staged && <p role="status" className="mt-3 flex items-center gap-2 rounded-xl border p-3 text-sm" style={{ borderColor: colors.border, background: colors.surfaceAlt }}><ShieldCheck size={16} />{t('settings.backup.restoreStaged')}</p>}
    </section>
  )
}
