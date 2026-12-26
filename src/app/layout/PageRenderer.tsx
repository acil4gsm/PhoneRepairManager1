import { lazy, Suspense } from 'react'
import { Wrench } from 'lucide-react'

import type { PageId } from '../config/navigation'
import { getPageTitleTranslationKey } from '../config/pageMetadata'
import type { BusinessCalendarSettings } from '../config/calendar'
import type { Language, TranslationKey } from '../i18n'
import type {
  ThemeConfig,
  ThemeColors,
  ThemeName,
  Mode,
} from '../config/theme'

const Dashboard = lazy(() => import('../../features/dashboard/Dashboard'))
const Settings = lazy(() => import('../../features/settings/Settings'))
const Employees = lazy(() => import('../../features/employees/Employees'))
const AuditLog = lazy(() => import('../../features/audit/AuditLog'))
const Customers = lazy(() => import('../../features/customers/Customers'))
const Devices = lazy(() => import('../../features/devices/Devices'))
const RepairOrders = lazy(() => import('../../features/repairs/RepairOrders'))
const Inventory = lazy(() => import('../../features/inventory/Inventory'))
const Suppliers = lazy(() => import('../../features/suppliers/Suppliers'))
const FinanceWorkspace = lazy(() => import('../../features/finance/FinanceWorkspace'))

interface PageRendererProps {
  activePage: PageId
  search: string
  themeName: ThemeName
  mode: Mode
  theme: ThemeConfig
  dark: boolean
  colors: ThemeColors
  onNavigate: (page: PageId) => void
  onThemeChange: (value: ThemeName) => void
  onModeChange: (value: Mode) => void
  language: Language
  onLanguageChange: (value: Language) => void
  calendarSettings: BusinessCalendarSettings
  t: (key: TranslationKey) => string
  authToken: string | null
  permissions: string[]
  canManageBackup: boolean
  canReadCustomers: boolean
  canWriteCustomers: boolean
  canReadDevices: boolean
  canWriteDevices: boolean
  canReadRepairs: boolean
  canManageRepairs: boolean
  canReadInventory: boolean
  canManageInventory: boolean
  canReadPurchasing: boolean
  canManagePurchasing: boolean
  canReadUsers: boolean
  canManageUsers: boolean
  canManageRoles: boolean
  canReadAudit: boolean
}

export default function PageRenderer({
  activePage,
  search,
  themeName,
  mode,
  theme,
  dark,
  colors,
  onNavigate,
  onThemeChange,
  onModeChange,
  language,
  onLanguageChange,
  calendarSettings,
  t,
  authToken,
  permissions,
  canManageBackup,
  canReadCustomers,
  canWriteCustomers,
  canReadDevices,
  canWriteDevices,
  canReadRepairs,
  canManageRepairs,
  canReadInventory,
  canManageInventory,
  canReadPurchasing,
  canManagePurchasing,
  canReadUsers,
  canManageUsers,
  canManageRoles,
  canReadAudit,
}: PageRendererProps) {
  return (
    <Suspense
      fallback={
        <section
          role="status"
          aria-live="polite"
          className="flex min-h-[400px] items-center justify-center rounded-2xl border"
          style={{
            background: colors.surface,
            borderColor: colors.border,
            color: colors.muted,
          }}
        >
          {t('common.loading')}
        </section>
      }
    >
      {activePage === 'Dashboard' ? (
        <Dashboard
          theme={theme}
          colors={colors}
          dark={dark}
          search={search}
          language={language}
          calendarSettings={calendarSettings}
          t={t}
          onNavigate={onNavigate}
          authToken={authToken}
          permissions={permissions}
        />
      ) : activePage === 'Customers' ? (
        <Customers
          token={authToken}
          canRead={canReadCustomers}
          canWrite={canWriteCustomers}
          language={language}
          theme={theme}
          colors={colors}
          t={t}
        />
      ) : activePage === 'Devices' ? (
        <Devices token={authToken} canRead={canReadDevices} canWrite={canWriteDevices} language={language} theme={theme} colors={colors} t={t} />
      ) : activePage === 'Repair Orders' ? (
        <RepairOrders token={authToken} canRead={canReadRepairs} canWrite={canManageRepairs} canReadInventory={canReadInventory} canManageInventory={canManageInventory} language={language} theme={theme} colors={colors} t={t} />
      ) : activePage === 'Inventory' ? (
        <Inventory key={`${authToken ?? 'signed-out'}:${canReadInventory}`} token={authToken} canRead={canReadInventory} canManage={canManageInventory} language={language} theme={theme} colors={colors} t={t} />
      ) : activePage === 'Suppliers' ? (
        <Suppliers
          key={`${authToken ?? 'signed-out'}:${canReadPurchasing}`}
          token={authToken}
          canRead={canReadPurchasing}
          canManage={canManagePurchasing}
          language={language}
          theme={theme}
          colors={colors}
          t={t}
        />
      ) : activePage === 'Invoices' ? (
        <FinanceWorkspace key={`${authToken ?? 'signed-out'}:sales`} mode="sales" token={authToken} permissions={permissions} language={language} theme={theme} colors={colors} t={t} />
      ) : activePage === 'Expenses' ? (
        <FinanceWorkspace key={`${authToken ?? 'signed-out'}:expenses`} mode="expenses" token={authToken} permissions={permissions} language={language} theme={theme} colors={colors} t={t} />
      ) : activePage === 'Reports' ? (
        <FinanceWorkspace key={`${authToken ?? 'signed-out'}:reports`} mode="reports" token={authToken} permissions={permissions} language={language} theme={theme} colors={colors} t={t} />
      ) : activePage === 'Employees' ? (
        <Employees token={authToken} canRead={canReadUsers} canManage={canManageUsers} canManageRoles={canManageRoles} colors={colors} t={t} />
      ) : activePage === 'Audit Log' ? (
        <AuditLog token={authToken} canRead={canReadAudit} colors={colors} t={t} />
      ) : activePage === 'Settings' ? (
        <Settings
          themeName={themeName}
          mode={mode}
          dark={dark}
          colors={colors}
          onThemeChange={onThemeChange}
          onModeChange={onModeChange}
          language={language}
          onLanguageChange={onLanguageChange}
          t={t}
          authToken={authToken}
          canManageBackup={canManageBackup}
        />
      ) : (
        <section
          className="flex min-h-[400px] flex-col items-center justify-center rounded-2xl border border-dashed p-8 text-center"
          style={{
            background: colors.surface,
            borderColor: colors.border,
          }}
        >
          <div
            className="mb-4 rounded-2xl p-4"
            style={{ background: theme.soft, color: theme.primary }}
          >
            <Wrench size={30} />
          </div>

          <h3 className="text-xl font-bold">{t(getPageTitleTranslationKey(activePage))}</h3>

          <p
            className="mt-2 max-w-md text-sm"
            style={{ color: colors.muted }}
          >
            {t('page.futureDescription')}
          </p>

          <button
            onClick={() => onNavigate('Dashboard')}
            className="mt-5 rounded-xl px-4 py-2.5 text-sm font-semibold text-white"
            style={{ background: theme.primary }}
          >
            {t('common.backToDashboard')}
          </button>
        </section>
      )}
    </Suspense>
  )
}
