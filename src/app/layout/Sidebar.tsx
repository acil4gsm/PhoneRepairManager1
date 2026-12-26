import { Menu, Wrench, X } from 'lucide-react'

import { navigation, type PageId } from '../config/navigation'
import type { ThemeConfig } from '../config/theme'
import { getPageTitleTranslationKey } from '../config/pageMetadata'
import type { TranslationKey } from '../i18n'

const groupTranslationKeys: Record<string, TranslationKey> = {
  Overview: 'navigation.overview',
  Operations: 'navigation.operations',
  Management: 'navigation.management',
  Finance: 'navigation.finance',
  System: 'navigation.system',
}

interface SidebarProps {
  activePage: PageId
  collapsed: boolean
  sidebarOpen: boolean
  theme: ThemeConfig
  canReadAudit: boolean
  onNavigate: (page: PageId) => void
  onClose: () => void
  onToggleCollapse: () => void
  t: (key: TranslationKey) => string
}

export default function Sidebar({
  activePage,
  collapsed,
  sidebarOpen,
  theme,
  canReadAudit,
  onNavigate,
  onClose,
  onToggleCollapse,
  t,
}: SidebarProps) {
  const visibleNavigation = navigation.filter(item => item.name !== 'Audit Log' || canReadAudit)

  return (
    <aside
      className={`fixed inset-y-0 start-0 z-40 flex flex-col text-white transition-all duration-300 lg:static lg:translate-x-0 ${
        sidebarOpen ? 'translate-x-0' : 'ltr:-translate-x-full rtl:translate-x-full'
      } w-[260px] ${collapsed ? 'lg:w-[88px]' : 'lg:w-[260px]'}`}
      style={{ background: theme.sidebar }}
    >
      <div className={`flex h-[76px] shrink-0 items-center border-b border-white/10 ${collapsed ? 'justify-center px-2' : 'gap-3 px-6'}`}>
        <div
          className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl text-white"
          style={{ background: theme.primary }}
        >
          <Wrench size={22} />
        </div>

        {!collapsed && (
          <div>
            <h1 className="text-[15px] font-bold tracking-wide">{t('app.name')}</h1>
            <p className="mt-0.5 text-[11px] text-slate-400">{t('app.subtitle')}</p>
          </div>
        )}

        <button
          aria-label={t('header.closeMenu')}
          className="ms-auto rounded-lg p-1 text-slate-400 hover:bg-white/10 lg:hidden"
          onClick={onClose}
        >
          <X size={18} />
        </button>
      </div>

      <div className="flex-1 overflow-y-auto px-3 py-6">
        {[...new Set(visibleNavigation.map(item => item.group))].map(group => (
          <div key={group} className="mb-6">
            {!collapsed && (
              <p className="mb-2 px-3 text-[10px] font-bold uppercase tracking-[1.5px] text-slate-500">
                {t(groupTranslationKeys[group])}
              </p>
            )}

            <nav className="space-y-1">
              {visibleNavigation.filter(item => item.group === group).map(item => {
                const Icon = item.icon
                const active = activePage === item.name

                return (
                  <button
                    key={item.name}
                    title={collapsed ? t(getPageTitleTranslationKey(item.name)) : undefined}
                    onClick={() => onNavigate(item.name)}
                    className={`flex w-full items-center gap-3 rounded-xl px-3 py-3 text-start text-[13px] transition ${
                      active
                        ? 'font-semibold text-white shadow-lg'
                        : 'text-slate-300 hover:bg-white/10 hover:text-white'
                    } ${collapsed ? 'justify-center' : ''}`}
                    style={active ? { background: theme.primary } : undefined}
                  >
                    <Icon size={19} />
                    {!collapsed && <span>{t(getPageTitleTranslationKey(item.name))}</span>}
                    {!collapsed && active && (
                      <span className="ms-auto h-1.5 w-1.5 rounded-full bg-white" />
                    )}
                  </button>
                )
              })}
            </nav>
          </div>
        ))}
      </div>

      <div className="border-t border-white/10 p-3">
        <button
          onClick={onToggleCollapse}
          className="mb-3 hidden w-full items-center justify-center gap-2 rounded-lg py-2 text-xs text-slate-400 hover:bg-white/10 hover:text-white lg:flex"
        >
          <Menu size={16} />
          {!collapsed && t('sidebar.collapse')}
        </button>

        <div className={`flex items-center gap-3 rounded-xl bg-white/10 p-3 ${collapsed ? 'justify-center' : ''}`}>
          <div
            className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full font-bold text-white"
            style={{ background: theme.primary }}
          >
            A
          </div>

          {!collapsed && (
            <div className="min-w-0">
              <p className="truncate text-xs font-semibold">{t('sidebar.administrator')}</p>
              <p className="mt-0.5 text-[10px] text-slate-400">{t('sidebar.ownerAccount')}</p>
            </div>
          )}
        </div>
      </div>
    </aside>
  )
}
