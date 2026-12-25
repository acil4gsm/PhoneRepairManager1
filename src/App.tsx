import { useEffect, useRef, useState } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { AlertTriangle } from 'lucide-react'
import AboutDialog from './app/components/AboutDialog'
import AuthGate, { type AuthenticatedSession } from './app/components/AuthGate'
import StartupRecoveryPanel from './features/settings/StartupRecoveryPanel'

import { languageMetadata, type TranslationKey } from './app/i18n'
import { useAppController } from './app/hooks/useAppController'
import Sidebar from './app/layout/Sidebar'
import Header from './app/layout/Header'
import PageRenderer from './app/layout/PageRenderer'
import { DEFAULT_BUSINESS_CALENDAR_SETTINGS } from './app/config/calendar'

type StartupErrorCode =
  | 'another_instance_running'
  | 'app_data_unavailable'
  | 'database_unavailable'
  | 'internal'

interface StartupStatus {
  status: 'ready' | 'failed'
  error_code?: StartupErrorCode
}

interface AuthSetupStatus {
  setup_required: boolean
}

type StartupViewState =
  | 'checking'
  | 'ready'
  | { status: 'failed'; errorCode: StartupErrorCode }

const startupErrorTranslation: Record<StartupErrorCode, TranslationKey> = {
  another_instance_running: 'startup.anotherInstanceRunning',
  app_data_unavailable: 'startup.appDataUnavailable',
  database_unavailable: 'startup.databaseUnavailable',
  internal: 'startup.internal',
}

function App() {
  const {
    activePage,
    search,
    sidebarOpen,
    collapsed,

    navigate,
    setSearch,
    openSidebar,
    closeSidebar,
    toggleSidebarCollapsed,

    themeName,
    mode,
    theme,
    dark,
    colors,
    changeTheme,
    changeMode,
    language,
    changeLanguage,
    t,
  } = useAppController()

  const [startupStatus, setStartupStatus] = useState<StartupViewState>(() =>
    isTauri() ? 'checking' : 'ready',
  )
  const [aboutOpen, setAboutOpen] = useState(false)
  const [authMode, setAuthMode] = useState<'checking' | 'setup' | 'login' | 'authenticated'>(() =>
    isTauri() ? 'checking' : 'authenticated',
  )
  const [authSession, setAuthSession] = useState<AuthenticatedSession | null>(null)
  const lastActivityAt = useRef(0)
  const lastSessionCheckAt = useRef(0)

  useEffect(() => {
    let active = true

    if (!isTauri()) return

    void invoke<StartupStatus>('get_startup_status')
      .then(async status => {
        if (!active) return

        if (status.status === 'failed') {
          setStartupStatus({
            status: 'failed',
            errorCode: status.error_code ?? 'internal',
          })
          return
        }

        setStartupStatus('ready')
        try {
          const authStatus = await invoke<AuthSetupStatus>('get_auth_setup_status')
          if (active) setAuthMode(authStatus.setup_required ? 'setup' : 'login')
        } catch {
          if (active) {
            setStartupStatus({ status: 'failed', errorCode: 'internal' })
          }
        }
      })
      .catch(() => {
        if (active) {
          setStartupStatus({ status: 'failed', errorCode: 'internal' })
        }
      })

    return () => {
      active = false
    }
  }, [])


  useEffect(() => {
    if (!authSession?.token || !isTauri()) return

    lastActivityAt.current = Date.now()
    lastSessionCheckAt.current = Date.now()

    const markActivity = () => {
      lastActivityAt.current = Date.now()
    }

    const interval = window.setInterval(() => {
      const now = Date.now()
      const idleFor = now - lastActivityAt.current
      const hasNewActivity = lastActivityAt.current > lastSessionCheckAt.current
      const idleLimitReached = idleFor >= 30 * 60 * 1000

      if (!hasNewActivity && !idleLimitReached) return

      lastSessionCheckAt.current = now
      void invoke('get_current_session', { token: authSession.token }).catch(() => {
        setAuthSession(null)
        setAuthMode('login')
      })
    }, 60_000)

    window.addEventListener('pointerdown', markActivity)
    window.addEventListener('keydown', markActivity)
    window.addEventListener('touchstart', markActivity)

    return () => {
      window.clearInterval(interval)
      window.removeEventListener('pointerdown', markActivity)
      window.removeEventListener('keydown', markActivity)
      window.removeEventListener('touchstart', markActivity)
    }
  }, [authSession?.token])

  async function signOut() {
    if (authSession?.token && isTauri()) {
      try {
        await invoke('logout', {
          token: authSession.token,
          clientInstanceId: null,
        })
      } catch {
        // The UI is locked even if the local database is unavailable.
      }
    }
    setAuthSession(null)
    setAuthMode('login')
  }

  if (startupStatus === 'checking' || (startupStatus === 'ready' && authMode === 'checking')) {
    return (
      <main
        className="flex min-h-screen items-center justify-center p-6"
        style={{ background: colors.page, color: colors.muted }}
        role="status"
        aria-live="polite"
      >
        {t('common.loading')}
      </main>
    )
  }

  if (startupStatus !== 'ready') {
    const errorKey = startupErrorTranslation[startupStatus.errorCode]

    return (
      <main
        dir={languageMetadata[language].direction}
        className="flex min-h-screen items-center justify-center p-6"
        style={{ background: colors.page, color: colors.text }}
      >
        <section
          role="alert"
          aria-live="assertive"
          className="w-full max-w-xl rounded-2xl border p-7 shadow-sm"
          style={{
            background: colors.surface,
            borderColor: colors.border,
          }}
        >
          <div
            className="mb-5 inline-flex rounded-2xl p-3"
            style={{ background: theme.soft, color: theme.primary }}
          >
            <AlertTriangle size={30} />
          </div>

          <h1 className="text-xl font-bold">{t('startup.title')}</h1>
          <p className="mt-2 text-sm" style={{ color: colors.muted }}>
            {t('startup.description')}
          </p>

          <p
            className="mt-5 rounded-xl border p-4 text-sm leading-7"
            style={{
              background: colors.page,
              borderColor: colors.border,
            }}
          >
            {t(errorKey)}
          </p>

          <p className="mt-5 text-xs leading-6" style={{ color: colors.muted }}>
            {t('startup.footer')}
          </p>
          {startupStatus.errorCode === 'database_unavailable' && (
            <StartupRecoveryPanel colors={colors} t={t} />
          )}
        </section>
      </main>
    )
  }


  if (startupStatus === 'ready' && authMode !== 'authenticated') {
    return (
      <AuthGate
        setupRequired={authMode === 'setup'}
        language={language}
        theme={theme}
        colors={colors}
        t={t}
        onLanguageChange={changeLanguage}
        onAuthenticated={session => {
          setAuthSession(session)
          setAuthMode('authenticated')
        }}
      />
    )
  }

  return (
    <div
      className="flex min-h-screen"
      style={{ background: colors.page, color: colors.text }}
    >
      {sidebarOpen && (
        <button
          aria-label={t('header.closeMenu')}
          className="fixed inset-0 z-30 bg-black/50 lg:hidden"
          onClick={closeSidebar}
        />
      )}

      <Sidebar
        activePage={activePage}
        collapsed={collapsed}
        sidebarOpen={sidebarOpen}
        theme={theme}
        canReadAudit={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('audit.read'))}
        t={t}
        onNavigate={navigate}
        onClose={closeSidebar}
        onToggleCollapse={toggleSidebarCollapsed}
      />

      <main className="min-w-0 flex-1">
        <Header
          activePage={activePage}
          search={search}
          theme={theme}
          colors={colors}
          t={t}
          onSearchChange={setSearch}
          onOpenSidebar={openSidebar}
          onOpenSettings={() => navigate('Settings')}
        />

        <div className="mx-auto max-w-[1600px] p-4 sm:p-7">
          <PageRenderer
            activePage={activePage}
            search={search}
            themeName={themeName}
            mode={mode}
            theme={theme}
            dark={dark}
            colors={colors}
            onNavigate={navigate}
            onThemeChange={changeTheme}
            onModeChange={changeMode}
            language={language}
            onLanguageChange={changeLanguage}
            calendarSettings={DEFAULT_BUSINESS_CALENDAR_SETTINGS}
            t={t}
            authToken={authSession?.token ?? null}
            permissions={authSession?.permissions ?? []}
            canManageBackup={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('backup.manage'))}
            canReadCustomers={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('customers.read'))}
            canWriteCustomers={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('customers.write'))}
            canReadDevices={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('devices.read'))}
            canWriteDevices={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('devices.write'))}
            canReadRepairs={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('repairs.read'))}
            canManageRepairs={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('repairs.manage'))}
            canReadInventory={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('inventory.read'))}
            canManageInventory={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('inventory.manage'))}
            canReadPurchasing={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('purchasing.read'))}
            canManagePurchasing={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('purchasing.manage'))}
            canReadUsers={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('users.read'))}
            canManageUsers={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('users.manage'))}
            canManageRoles={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('roles.manage'))}
            canReadAudit={Boolean(authSession?.user.is_super_admin || authSession?.permissions.includes('audit.read'))}
          />

          <footer
            className="mt-8 pb-2 text-center text-[10px]"
            style={{ color: colors.muted }}
          >
            <span>{t('app.name')} · {t('app.version')} · {t('common.demoData')}</span>
            <span aria-hidden="true"> · </span>
            <span className="font-semibold">Veltrano Digital</span>
            <button
              className="ms-2 underline underline-offset-2 hover:opacity-80"
              onClick={() => setAboutOpen(true)}
              type="button"
            >
              {t('about.productAttribution')}
            </button>
            {authSession && (
              <>
                <span aria-hidden="true"> · </span>
                <button
                  className="underline underline-offset-2 hover:opacity-80"
                  onClick={() => void signOut()}
                  type="button"
                >
                  {t('auth.signOut')}
                </button>
              </>
            )}
          </footer>
        </div>
      </main>
      {aboutOpen && (
        <AboutDialog
          colors={colors}
          t={t}
          onClose={() => setAboutOpen(false)}
        />
      )}
    </div>
  )
}

export default App
