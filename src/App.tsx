import { useAppController } from './app/hooks/useAppController'
import Sidebar from './app/layout/Sidebar'
import Header from './app/layout/Header'
import PageRenderer from './app/layout/PageRenderer'
import { DEFAULT_BUSINESS_CALENDAR_SETTINGS } from './app/config/calendar'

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
            {t('app.name')} · {t('app.version')} · {t('common.demoData')}
          </footer>
        </div>
      </main>
    </div>
  )
}

export default App
