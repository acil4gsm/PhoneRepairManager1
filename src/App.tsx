import { useEffect, useState } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { AlertTriangle } from 'lucide-react'
import AboutDialog from './app/components/AboutDialog'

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

  useEffect(() => {
    let active = true

    if (!isTauri()) return

    void invoke<StartupStatus>('get_startup_status')
      .then(status => {
        if (!active) return

        if (status.status === 'failed') {
          setStartupStatus({
            status: 'failed',
            errorCode: status.error_code ?? 'internal',
          })
        } else {
          setStartupStatus('ready')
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

  if (startupStatus === 'checking') {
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
        </section>
      </main>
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
