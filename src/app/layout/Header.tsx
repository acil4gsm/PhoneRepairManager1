import { Menu, Search } from 'lucide-react'
import type { ThemeConfig, ThemeColors } from '../config/theme'
import type { PageId } from '../config/navigation'
import type { TranslationKey } from '../i18n'

const pageTranslationKeys: Record<PageId, TranslationKey> = {
  'Dashboard': 'page.dashboard',
  'Repair Orders': 'page.repairOrders',
  'Customers': 'page.customers',
  'Devices': 'page.devices',
  'Inventory': 'page.inventory',
  'Suppliers': 'page.suppliers',
  'Invoices': 'page.invoices',
  'Expenses': 'page.expenses',
  'Reports': 'page.reports',
  'Settings': 'page.settings',
  'Employees': 'page.employees',
  'Audit Log': 'page.auditLog',
}

interface HeaderProps {
  activePage: PageId
  search: string
  theme: ThemeConfig
  colors: ThemeColors
  onSearchChange: (value: string) => void
  onOpenSidebar: () => void
  onOpenSettings: () => void
  t: (key: TranslationKey) => string
}

export default function Header({
  activePage,
  search,
  theme,
  colors,
  onSearchChange,
  onOpenSidebar,
  onOpenSettings,
  t,
}: HeaderProps) {
  return (
    <header
      className="sticky top-0 z-20 flex h-[76px] items-center justify-between border-b px-4 sm:px-7"
      style={{ background: colors.surface, borderColor: colors.border }}
    >
      <div className="flex items-center gap-3">
        <button
          aria-label={t('header.openMenu')}
          className="rounded-lg p-2 hover:bg-slate-100 lg:hidden"
          style={{ color: colors.text }}
          onClick={onOpenSidebar}
        >
          <Menu size={21} />
        </button>

        <div>
          <h2 className="text-lg font-bold">{t(pageTranslationKeys[activePage])}</h2>
          <p
            className="hidden text-[11px] sm:block"
            style={{ color: colors.muted }}
          >
            {t('app.subtitle')}
          </p>
        </div>
      </div>

      <div className="flex items-center gap-2 sm:gap-4">
        {activePage === 'Dashboard' && (
          <label
            className="hidden items-center gap-2 rounded-xl border px-3 py-2 md:flex"
            style={{ borderColor: colors.border, background: colors.surfaceAlt }}
          >
            <Search size={16} style={{ color: colors.muted }} />

            <input
              type="search"
              aria-label={t('header.searchRepairOrders')}
              value={search}
              onChange={event => onSearchChange(event.target.value)}
              placeholder={t('header.searchRepairOrders')}
              className="w-44 bg-transparent text-xs outline-none"
              style={{ color: colors.text }}
            />
          </label>
        )}

        <button
          aria-label={t('header.openSettings')}
          onClick={onOpenSettings}
          className="flex h-9 w-9 items-center justify-center rounded-full text-sm font-bold"
          style={{ background: theme.soft, color: theme.primary }}
        >
          A
        </button>
      </div>
    </header>
  )
}
