import { useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { LockKeyhole, ShieldCheck } from 'lucide-react'

import {
  languageMetadata,
  type Language,
  type TranslationKey,
} from '../i18n'
import type { ThemeColors, ThemeConfig } from '../config/theme'

export interface AuthenticatedSession {
  token: string
  user: {
    id: string
    username: string
    display_name: string
    is_super_admin: boolean
  }
  permissions: string[]
  expires_at_utc: string
}

interface AuthGateProps {
  setupRequired: boolean
  language: Language
  theme: ThemeConfig
  colors: ThemeColors
  t: (key: TranslationKey) => string
  onLanguageChange: (language: Language) => void
  onAuthenticated: (session: AuthenticatedSession) => void
}

function getErrorCode(error: unknown): string {
  if (typeof error === 'object' && error !== null && 'code' in error) {
    return String((error as { code?: unknown }).code ?? '')
  }
  return ''
}

export default function AuthGate({
  setupRequired,
  language,
  theme,
  colors,
  t,
  onLanguageChange,
  onAuthenticated,
}: AuthGateProps) {
  const [username, setUsername] = useState('')
  const [displayName, setDisplayName] = useState('')
  const [password, setPassword] = useState('')
  const [confirmPassword, setConfirmPassword] = useState('')
  const [busy, setBusy] = useState(false)
  const [errorMessage, setErrorMessage] = useState('')

  const direction = languageMetadata[language].direction

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setErrorMessage('')

    if (setupRequired && password !== confirmPassword) {
      setErrorMessage(t('auth.passwordMismatch'))
      return
    }

    if (setupRequired && password.length < 12) {
      setErrorMessage(t('auth.passwordMinimum'))
      return
    }

    setBusy(true)
    try {
      const session = setupRequired
        ? await invoke<AuthenticatedSession>('bootstrap_super_admin', {
            username,
            displayName,
            password,
            clientInstanceId: null,
          })
        : await invoke<AuthenticatedSession>('login', {
            username,
            password,
            clientInstanceId: null,
          })

      setPassword('')
      setConfirmPassword('')
      onAuthenticated(session)
    } catch (requestError) {
      const code = getErrorCode(requestError)
      if (code === 'authentication_failed') {
        setErrorMessage(t('auth.authenticationFailed'))
      } else if (code === 'setup_already_completed') {
        setErrorMessage(t('auth.setupCompleted'))
      } else if (code === 'invalid_input') {
        setErrorMessage(t('auth.invalidInput'))
      } else {
        setErrorMessage(t('auth.genericError'))
      }
    } finally {
      setBusy(false)
    }
  }

  const title = setupRequired ? t('auth.setupTitle') : t('auth.loginTitle')
  const description = setupRequired
    ? t('auth.setupDescription')
    : t('auth.loginDescription')

  return (
    <main
      dir={direction}
      className="flex min-h-screen items-center justify-center p-5 sm:p-8"
      style={{ background: colors.page, color: colors.text }}
    >
      <section
        className="w-full max-w-md overflow-hidden rounded-3xl border shadow-xl"
        style={{ background: colors.surface, borderColor: colors.border }}
      >
        <div className="p-7 sm:p-9">
          <div className="mb-7 flex items-center justify-between gap-4">
            <div
              className="flex h-12 w-12 items-center justify-center rounded-2xl"
              style={{ background: theme.soft, color: theme.primary }}
            >
              {setupRequired ? <ShieldCheck size={25} /> : <LockKeyhole size={25} />}
            </div>
            <label className="flex items-center gap-2 text-xs" style={{ color: colors.muted }}>
              <span>{t('auth.language')}</span>
              <select
                value={language}
                onChange={event => onLanguageChange(event.target.value as Language)}
                className="rounded-lg border px-2 py-2 text-sm outline-none"
                style={{
                  color: colors.text,
                  background: colors.surfaceAlt,
                  borderColor: colors.border,
                }}
                aria-label={t('auth.language')}
              >
                <option value="en">English</option>
                <option value="ar">العربية</option>
                <option value="fr">Français</option>
              </select>
            </label>
          </div>

          <p className="text-xs font-semibold uppercase tracking-[0.16em]" style={{ color: theme.primary }}>
            Veltrano Digital
          </p>
          <h1 className="mt-2 text-2xl font-bold tracking-tight">{title}</h1>
          <p className="mt-2 text-sm leading-6" style={{ color: colors.muted }}>
            {description}
          </p>

          <form className="mt-7 space-y-4" onSubmit={handleSubmit}>
            <label className="block space-y-1.5 text-sm font-medium">
              <span>{t('auth.username')}</span>
              <input
                autoComplete="username"
                autoFocus
                required
                minLength={3}
                maxLength={64}
                value={username}
                onChange={event => setUsername(event.target.value)}
                className="w-full rounded-xl border px-4 py-3 outline-none transition focus:ring-2"
                style={{
                  color: colors.text,
                  background: colors.surfaceAlt,
                  borderColor: colors.border,
                  outlineColor: theme.primary,
                }}
              />
            </label>

            {setupRequired && (
              <label className="block space-y-1.5 text-sm font-medium">
                <span>{t('auth.displayName')}</span>
                <input
                  autoComplete="name"
                  required
                  maxLength={120}
                  value={displayName}
                  onChange={event => setDisplayName(event.target.value)}
                  className="w-full rounded-xl border px-4 py-3 outline-none"
                  style={{
                    color: colors.text,
                    background: colors.surfaceAlt,
                    borderColor: colors.border,
                  }}
                />
              </label>
            )}

            <label className="block space-y-1.5 text-sm font-medium">
              <span>{t('auth.password')}</span>
              <input
                type="password"
                autoComplete={setupRequired ? 'new-password' : 'current-password'}
                required
                minLength={setupRequired ? 12 : 1}
                maxLength={1024}
                value={password}
                onChange={event => setPassword(event.target.value)}
                className="w-full rounded-xl border px-4 py-3 outline-none"
                style={{
                  color: colors.text,
                  background: colors.surfaceAlt,
                  borderColor: colors.border,
                }}
              />
            </label>

            {setupRequired && (
              <label className="block space-y-1.5 text-sm font-medium">
                <span>{t('auth.confirmPassword')}</span>
                <input
                  type="password"
                  autoComplete="new-password"
                  required
                  minLength={12}
                  maxLength={1024}
                  value={confirmPassword}
                  onChange={event => setConfirmPassword(event.target.value)}
                  className="w-full rounded-xl border px-4 py-3 outline-none"
                  style={{
                    color: colors.text,
                    background: colors.surfaceAlt,
                    borderColor: colors.border,
                  }}
                />
              </label>
            )}

            {errorMessage && (
              <p
                role="alert"
                className="rounded-xl border px-4 py-3 text-sm leading-6"
                style={{
                  color: '#b91c1c',
                  borderColor: '#fecaca',
                  background: '#fef2f2',
                }}
              >
                {errorMessage}
              </p>
            )}

            <button
              type="submit"
              disabled={busy}
              className="flex w-full items-center justify-center rounded-xl px-4 py-3 text-sm font-semibold text-white transition hover:brightness-105 disabled:cursor-not-allowed disabled:opacity-60"
              style={{ background: theme.primary }}
            >
              {busy
                ? setupRequired
                  ? t('auth.settingUp')
                  : t('auth.signingIn')
                : setupRequired
                  ? t('auth.createAccount')
                  : t('auth.signIn')}
            </button>
          </form>
        </div>
        <div
          className="border-t px-7 py-4 text-center text-xs"
          style={{ borderColor: colors.border, color: colors.muted }}
        >
          Phone Repair Manager · Veltrano Digital
        </div>
      </section>
    </main>
  )
}
