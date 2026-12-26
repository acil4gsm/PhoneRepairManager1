import { useEffect, useState } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { AlertCircle, CheckCircle2, FileArchive, ShieldCheck } from 'lucide-react'
import type { ThemeColors } from '../../app/config/theme'
import type { TranslationKey } from '../../app/i18n'

interface AutomaticBackupSetupStatus {
  configured: boolean
}

interface BackupReport {
  format_version: number
  created_at_utc: string
  schema_version: number
  encrypted_bytes: number
  integrity_verified: boolean
  foreign_keys_verified: boolean
  recovery_key_cached?: boolean
  automatic?: boolean
}

interface RestoreStagingReport {
  schema_version: number
  encrypted_bytes: number
  integrity_verified: boolean
  foreign_keys_verified: boolean
  restart_required: boolean
}

interface BackupPanelProps {
  token: string | null
  allowed: boolean
  colors: ThemeColors
  t: (key: TranslationKey) => string
}

export default function BackupPanel({ token, allowed, colors, t }: BackupPanelProps) {
  const [path, setPath] = useState('')
  const [password, setPassword] = useState('')
  const [confirmation, setConfirmation] = useState('')
  const [busy, setBusy] = useState(false)
  const [report, setReport] = useState<BackupReport | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [validated, setValidated] = useState(false)
  const [restoreStaged, setRestoreStaged] = useState(false)
  const [automaticSetup, setAutomaticSetup] = useState<AutomaticBackupSetupStatus | null>(null)
  const [automaticSetupLoadFailed, setAutomaticSetupLoadFailed] = useState(false)
  const [recoveryCode, setRecoveryCode] = useState<string | null>(null)
  const [recoveryCodeAcknowledged, setRecoveryCodeAcknowledged] = useState(false)
  const [setupBusy, setSetupBusy] = useState(false)
  const [externalDirectory, setExternalDirectory] = useState('')
  const [externalBusy, setExternalBusy] = useState(false)

  useEffect(() => {
    let active = true
    if (!token || !allowed || !isTauri()) return
    void invoke<string | null>('get_automatic_backup_external_directory', { token })
      .then(result => { if (active) setExternalDirectory(result ?? '') })
      .catch(() => { if (active) setError(t('settings.backup.externalDirectoryLoadFailed')) })
    void invoke<AutomaticBackupSetupStatus>('get_automatic_backup_setup_status', { token })
      .then(result => {
        if (active) {
          setAutomaticSetup(result)
          setAutomaticSetupLoadFailed(false)
        }
      })
      .catch(() => {
        if (active) {
          setAutomaticSetup(null)
          setAutomaticSetupLoadFailed(true)
        }
      })
    return () => { active = false }
  }, [token, allowed])

  async function retryAutomaticSetupStatus() {
    if (!token || !allowed || !isTauri() || setupBusy) return
    setSetupBusy(true)
    try {
      const result = await invoke<AutomaticBackupSetupStatus>('get_automatic_backup_setup_status', { token })
      setAutomaticSetup(result)
      setAutomaticSetupLoadFailed(false)
    } catch {
      setAutomaticSetupLoadFailed(true)
    } finally {
      setSetupBusy(false)
    }
  }

  async function saveExternalDirectory() {
    if (!token || !allowed || !isTauri() || externalBusy) return
    setExternalBusy(true)
    setError(null)
    try {
      const result = await invoke<string | null>('set_automatic_backup_external_directory', {
        token,
        externalDirectory: externalDirectory.trim() || null,
      })
      setExternalDirectory(result ?? '')
    } catch {
      setError(t('settings.backup.externalDirectorySaveFailed'))
    } finally {
      setExternalBusy(false)
    }
  }

  async function beginAutomaticSetup() {
    if (!token || !allowed || !isTauri() || setupBusy) return
    setError(null)
    setSetupBusy(true)
    try {
      const code = await invoke<string>('begin_automatic_backup_setup', { token })
      setRecoveryCode(code)
      setRecoveryCodeAcknowledged(false)
    } catch {
      setError(t('settings.backup.automaticSetupFailed'))
    } finally {
      setSetupBusy(false)
    }
  }

  async function confirmAutomaticSetup() {
    if (!token || !allowed || !isTauri() || !recoveryCode || !recoveryCodeAcknowledged || setupBusy) return
    setError(null)
    setSetupBusy(true)
    try {
      const result = await invoke<AutomaticBackupSetupStatus>('confirm_automatic_backup_setup', {
        token,
        acknowledgedSavedOffline: true,
      })
      setAutomaticSetup(result)
      setRecoveryCode(null)
      setRecoveryCodeAcknowledged(false)
    } catch {
      setError(t('settings.backup.automaticSetupFailed'))
    } finally {
      setSetupBusy(false)
    }
  }

  async function runBackup() {
    setError(null)
    setReport(null)
    setValidated(false)
    if (!token || !allowed || !isTauri()) return
    if (password.length < 12 || password.length > 1024) {
      setError(t('settings.backup.passwordMinimum'))
      return
    }
    if (password !== confirmation) {
      setError(t('settings.backup.passwordMismatch'))
      return
    }
    if (!path.trim() || !path.toLowerCase().endsWith('.prmbak')) {
      setError(t('settings.backup.pathHint'))
      return
    }
    setBusy(true)
    try {
      const result = await invoke<BackupReport>('create_backup', {
        token,
        destinationPath: path.trim(),
        recoveryPassword: password,
      })
      setReport(result)
      setPassword('')
      setConfirmation('')
    } catch {
      setError(t('settings.backup.operationFailed'))
    } finally {
      setBusy(false)
    }
  }

  async function runAutomaticBackup() {
    setError(null)
    setReport(null)
    setValidated(false)
    if (!token || !allowed || !isTauri()) return
    if (!path.trim() || !path.toLowerCase().endsWith('.prmbak')) {
      setError(t('settings.backup.pathHint'))
      return
    }
    setBusy(true)
    try {
      const result = await invoke<BackupReport>('create_automatic_backup', {
        token,
        destinationPath: path.trim(),
      })
      setReport({ ...result, automatic: true })
      setPassword('')
      setConfirmation('')
    } catch {
      setError(t('settings.backup.operationFailed'))
    } finally {
      setBusy(false)
    }
  }

  async function validateBackup() {
    setError(null)
    setReport(null)
    setValidated(false)
    if (!token || !allowed || !isTauri()) return
    if (password.length > 0 && (password.length < 12 || password.length > 1024)) {
      setError(t('settings.backup.passwordMinimum'))
      return
    }
    if (!path.trim() || !path.toLowerCase().endsWith('.prmbak')) {
      setError(t('settings.backup.pathHint'))
      return
    }
    setBusy(true)
    try {
      const result = await invoke<BackupReport>('validate_backup', {
        token,
        archivePath: path.trim(),
        recoveryPassword: password,
      })
      setReport(result)
      setValidated(true)
      setPassword('')
      setConfirmation('')
    } catch {
      setError(t('settings.backup.operationFailed'))
    } finally {
      setBusy(false)
    }
  }


  async function stageRestore() {
    setError(null)
    setReport(null)
    setValidated(false)
    setRestoreStaged(false)
    if (!token || !allowed || !isTauri()) return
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
      const result = await invoke<RestoreStagingReport>('stage_backup_restore', {
        token,
        archivePath: path.trim(),
        recoveryPassword: password,
      })
      setRestoreStaged(result.restart_required)
      setPassword('')
      setConfirmation('')
    } catch {
      setError(t('settings.backup.operationFailed'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="mb-6 rounded-2xl border p-5" style={{ background: colors.surface, borderColor: colors.border }}>
      <div className="flex items-center gap-3">
        <div className="rounded-xl p-3" style={{ background: colors.surfaceAlt }}>
          <FileArchive size={22} />
        </div>
        <div>
          <h3 className="text-sm font-bold">{t('settings.backup.title')}</h3>
          <p className="mt-1 text-xs" style={{ color: colors.muted }}>{t('settings.backup.description')}</p>
        </div>
      </div>

      {!allowed && <p className="mt-4 text-sm" style={{ color: colors.muted }}>{t('settings.backup.permissionRequired')}</p>}

      <div className="mt-4 rounded-xl border p-4" style={{ borderColor: colors.border, background: colors.surfaceAlt }}>
        <h4 className="text-sm font-semibold">{t('settings.backup.automaticTitle')}</h4>
        <p className="mt-1 text-xs" style={{ color: colors.muted }}>{t('settings.backup.automaticDescription')}</p>
        {automaticSetupLoadFailed && !recoveryCode && (
          <div role="alert" className="mt-3 grid gap-2 text-sm">
            <p>{t('settings.backup.automaticSetupStatusUnavailable')}</p>
            <button type="button" onClick={() => void retryAutomaticSetupStatus()} disabled={setupBusy}
              className="w-fit rounded-xl border px-4 py-2 text-sm font-semibold disabled:opacity-50"
              style={{ borderColor: colors.border, color: colors.text }}>
              {setupBusy ? t('common.loading') : t('settings.backup.retryAutomaticSetupStatus')}
            </button>
          </div>
        )}
        {automaticSetup?.configured ? (
          <>
            <p role="status" className="mt-3 text-sm font-semibold">{t('settings.backup.automaticConfigured')}</p>
            <p className="mt-2 text-xs" style={{ color: colors.muted }}>{t('settings.backup.dailySchedule')}</p>
            <div className="mt-3 grid gap-2">
              <label className="grid gap-1 text-xs font-semibold">
                {t('settings.backup.externalDirectory')}
                <input value={externalDirectory} onChange={event => setExternalDirectory(event.target.value)}
                  disabled={externalBusy || !allowed} placeholder={t('settings.backup.externalDirectoryHint')}
                  className="rounded-xl border bg-transparent px-3 py-2 text-sm font-normal outline-none"
                  style={{ borderColor: colors.border, color: colors.text }} />
              </label>
              <p className="text-xs" style={{ color: colors.muted }}>{t('settings.backup.externalDirectoryDescription')}</p>
              <button type="button" onClick={() => void saveExternalDirectory()} disabled={externalBusy || !allowed}
                className="w-fit rounded-xl border px-4 py-2 text-sm font-semibold disabled:opacity-50"
                style={{ borderColor: colors.border, color: colors.text }}>
                {externalBusy ? t('common.loading') : t('settings.backup.saveExternalDirectory')}
              </button>
            </div>
          </>
        ) : recoveryCode ? (
          <div className="mt-3 grid gap-3">
            <p className="text-xs" style={{ color: colors.muted }}>{t('settings.backup.recoveryCodeWarning')}</p>
            <textarea readOnly value={recoveryCode} rows={3} className="w-full select-all rounded-lg border bg-transparent p-3 text-center font-mono text-sm tracking-wider"
              style={{ borderColor: colors.border, color: colors.text }} aria-label={t('settings.backup.recoveryCode')} />
            <label className="flex items-start gap-2 text-xs">
              <input type="checkbox" checked={recoveryCodeAcknowledged} onChange={event => setRecoveryCodeAcknowledged(event.target.checked)} disabled={setupBusy} />
              <span>{t('settings.backup.recoveryCodeSaved')}</span>
            </label>
            <button type="button" onClick={() => void confirmAutomaticSetup()} disabled={setupBusy || !recoveryCodeAcknowledged}
              className="rounded-xl px-4 py-2 text-sm font-semibold text-white disabled:opacity-50" style={{ background: colors.text }}>
              {setupBusy ? t('common.loading') : t('settings.backup.confirmAutomaticSetup')}
            </button>
          </div>
        ) : (
          <button type="button" onClick={() => void beginAutomaticSetup()} disabled={busy || setupBusy || !allowed || automaticSetup === null || automaticSetupLoadFailed}
            className="mt-3 rounded-xl border px-4 py-2 text-sm font-semibold disabled:opacity-50" style={{ borderColor: colors.border, color: colors.text }}>
            {setupBusy ? t('common.loading') : t('settings.backup.beginAutomaticSetup')}
          </button>
        )}
      </div>

      <div className="mt-4 grid gap-3">
        <label className="grid gap-1 text-xs font-semibold">
          {t('settings.backup.filePath')}
          <input value={path} onChange={event => setPath(event.target.value)} disabled={busy || !allowed}
            placeholder={t('settings.backup.pathHint')} className="rounded-xl border bg-transparent px-3 py-2 text-sm font-normal outline-none"
            style={{ borderColor: colors.border, color: colors.text }} />
        </label>
        <label className="grid gap-1 text-xs font-semibold">
          {t('settings.backup.recoveryPassword')}
          <input type="password" autoComplete="new-password" value={password} onChange={event => setPassword(event.target.value)}
            disabled={busy || !allowed} className="rounded-xl border bg-transparent px-3 py-2 text-sm font-normal outline-none"
            style={{ borderColor: colors.border, color: colors.text }} />
        </label>
        <label className="grid gap-1 text-xs font-semibold">
          {t('settings.backup.confirmPassword')}
          <input type="password" autoComplete="new-password" value={confirmation} onChange={event => setConfirmation(event.target.value)}
            disabled={busy || !allowed} className="rounded-xl border bg-transparent px-3 py-2 text-sm font-normal outline-none"
            style={{ borderColor: colors.border, color: colors.text }} />
        </label>
      </div>

      <div className="mt-4 flex flex-wrap gap-2">
        <button type="button" onClick={() => void runBackup()} disabled={busy || !allowed}
          className="rounded-xl px-4 py-2 text-sm font-semibold text-white disabled:opacity-50" style={{ background: colors.text }}>
          {busy ? t('common.loading') : t('settings.backup.create')}
        </button>
        {automaticSetup?.configured && (
          <button type="button" onClick={() => void runAutomaticBackup()} disabled={busy || !allowed}
            className="rounded-xl border px-4 py-2 text-sm font-semibold disabled:opacity-50"
            style={{ borderColor: colors.border, color: colors.text }}>
            {busy ? t('common.loading') : t('settings.backup.createAutomaticNow')}
          </button>
        )}
        <button type="button" onClick={() => void validateBackup()} disabled={busy || !allowed}
          className="rounded-xl border px-4 py-2 text-sm font-semibold disabled:opacity-50"
          style={{ borderColor: colors.border, color: colors.text }}>
          {t('settings.backup.verify')}
        </button>
        <button type="button" onClick={() => void stageRestore()} disabled={busy || !allowed}
          className="rounded-xl border px-4 py-2 text-sm font-semibold disabled:opacity-50"
          style={{ borderColor: colors.border, color: colors.text }}>
          {t('settings.backup.prepareRestore')}
        </button>
      </div>

      {restoreStaged && <p role="status" className="mt-3 rounded-xl border p-3 text-sm" style={{ borderColor: colors.border, background: colors.surfaceAlt }}>{t('settings.backup.restoreStaged')}</p>}
      {error && <p role="alert" className="mt-3 flex items-center gap-2 text-sm text-red-600"><AlertCircle size={16} />{error}</p>}
      {report && (
        <div role="status" className="mt-4 rounded-xl border p-3" style={{ borderColor: colors.border, background: colors.surfaceAlt }}>
          <p className="flex items-center gap-2 text-sm font-semibold"><CheckCircle2 size={17} />{t(validated ? 'settings.backup.validationSuccess' : 'settings.backup.createSuccess')}</p>
          <p className="mt-2 flex items-center gap-2 text-xs"><ShieldCheck size={14} />{t('settings.backup.integrityVerified')}</p>
          <p className="mt-1 text-xs">{t('settings.backup.schemaVersion')}: {report.schema_version}</p>
          <p className="mt-1 text-xs">{t('settings.backup.encryptedSize')}: {Math.ceil(report.encrypted_bytes / 1024)} KB</p>
          {!validated && !report.automatic && <p className="mt-1 text-xs">{t(report.recovery_key_cached ? 'settings.backup.recoveryKeyCached' : 'settings.backup.recoveryKeyNotCached')}</p>}
        </div>
      )}
    </section>
  )
}
