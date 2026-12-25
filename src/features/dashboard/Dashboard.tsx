import { useEffect, useMemo, useState } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import {
  AlertCircle,
  ArrowUpRight,
  CalendarDays,
  CheckCircle2,
  Clock,
  ClipboardList,
  Users,
  Wrench,
  Plus,
} from 'lucide-react'
import {
  Area,
  AreaChart,
  Bar,
  BarChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts'

import type { ThemeConfig, ThemeColors } from '../../app/config/theme'
import type { PageId } from '../../app/config/navigation'
import {
  formatCurrency,
  formatDate,
  languageMetadata,
  type Language,
  type TranslationKey,
} from '../../app/i18n'
import {
  getWeekdayLabels,
  getWeekdayOrder,
  type BusinessCalendarSettings,
} from '../../app/config/calendar'
import MiniCard from './components/MiniCard'
import StatCard from './components/StatCard'
import StatusBadge from './components/StatusBadge'

interface RecentRepair {
  id: string
  job_number: string
  customer_name: string
  device_label: string
  problem_description: string
  status: string
  amount_minor: number | null
}

interface DashboardSummary {
  repairs_total: number | null
  repairs_in_progress: number | null
  repairs_ready: number | null
  pending_diagnoses: number | null
  completed_today: number | null
  total_customers: number | null
  low_stock_items: number | null
  total_sales_base_minor: number | null
  recent_repairs: RecentRepair[]
  weekly_activity: { weekday: string; repair_count: number }[]
  monthly_revenue: { month: string; revenue_base_minor: number }[]
}

interface DashboardProps {
  theme: ThemeConfig
  colors: ThemeColors
  dark: boolean
  search: string
  language: Language
  calendarSettings: BusinessCalendarSettings
  t: (key: TranslationKey) => string
  onNavigate: (page: PageId) => void
  authToken: string | null
  permissions: string[]
}

const weekdayNumbers: Record<string, string> = {
  sunday: '0',
  monday: '1',
  tuesday: '2',
  wednesday: '3',
  thursday: '4',
  friday: '5',
  saturday: '6',
}

const statusLabels: Record<string, string> = {
  diagnosing: 'Under Diagnosis',
  waiting_parts: 'Waiting for Parts',
  in_repair: 'In Progress',
  ready: 'Ready for Pickup',
}

export default function Dashboard({
  theme,
  colors,
  dark,
  search,
  language,
  calendarSettings,
  t,
  onNavigate,
  authToken,
  permissions,
}: DashboardProps) {
  const locale = languageMetadata[language].locale
  const includeRepairs = permissions.includes('repairs.read')
  const includeCustomers = permissions.includes('customers.read')
  const includeInventory = permissions.includes('inventory.read')
  const includeFinance = permissions.includes('reports.read')
  const [summary, setSummary] = useState<DashboardSummary | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')

  useEffect(() => {
    let active = true
    const timer = window.setTimeout(() => {
      if (!authToken || !isTauri()) {
        setSummary(null)
        setLoading(false)
        return
      }
      setLoading(true)
      setError('')
      void invoke<DashboardSummary>('get_dashboard_summary', {
        token: authToken,
        includeRepairs,
        includeCustomers,
        includeInventory,
        includeFinance,
      }).then(result => {
        if (active) setSummary(result)
      }).catch(() => {
        if (active) setError(t('dashboard.loadFailed'))
      }).finally(() => {
        if (active) setLoading(false)
      })
    }, 0)
    return () => {
      active = false
      window.clearTimeout(timer)
    }
  }, [authToken, includeRepairs, includeCustomers, includeInventory, includeFinance, t])

  const filteredRepairs = useMemo(() => {
    const query = search.trim().toLocaleLowerCase(locale)
    const rows = summary?.recent_repairs ?? []
    if (!query) return rows
    return rows.filter(repair =>
      [repair.job_number, repair.customer_name, repair.device_label, repair.problem_description, repair.status]
        .some(value => value.toLocaleLowerCase(locale).includes(query)),
    )
  }, [summary, search, locale])

  const chartMonths = useMemo(() => {
    const formatter = new Intl.DateTimeFormat(locale, { month: 'short', timeZone: 'UTC' })
    const current = new Date()
    return Array.from({ length: 7 }, (_, index) => {
      const date = new Date(Date.UTC(current.getFullYear(), current.getMonth() - 6 + index, 1))
      return {
        key: date.toISOString().slice(0, 7),
        label: formatter.format(date),
      }
    })
  }, [locale])

  const localizedRevenueData = chartMonths.map(month => ({
    month: month.label,
    revenue: summary?.monthly_revenue.find(item => item.month === month.key)?.revenue_base_minor ?? 0,
  }))

  const chartWeekdays = getWeekdayLabels(locale, calendarSettings.weekStartDay)
  const localizedRepairData = getWeekdayOrder(calendarSettings.weekStartDay).map((weekday, index) => ({
    name: chartWeekdays[index],
    repairs: summary?.weekly_activity.find(item => item.weekday === weekdayNumbers[weekday])?.repair_count ?? 0,
  }))

  const value = (amount: number | null | undefined) =>
    loading ? '…' : amount === null || amount === undefined ? '—' : amount.toLocaleString(locale)

  return (
    <>
      <div className="mb-7 flex flex-wrap items-center justify-between gap-4">
        <div>
          <p className="mb-1 text-xs font-medium" style={{ color: colors.muted }}>
            {formatDate(new Date(), language, {
              weekday: 'long',
              day: 'numeric',
              month: 'long',
              year: 'numeric',
            })}
          </p>
          <h3 className="text-2xl font-bold tracking-tight">{t('dashboard.overview')}</h3>
          <p className="mt-1 text-sm" style={{ color: colors.muted }}>{t('dashboard.welcome')}</p>
        </div>
        {permissions.includes('repairs.manage') && (
          <button
            onClick={() => onNavigate('Repair Orders')}
            className="flex items-center gap-2 rounded-xl px-4 py-3 text-sm font-semibold text-white shadow-sm transition hover:opacity-90"
            style={{ background: theme.primary }}
          >
            <Plus size={17} />
            {t('dashboard.newRepairOrder')}
          </button>
        )}
      </div>

      {error && <p role="alert" className="mb-5 rounded-xl border border-red-300 bg-red-50 p-3 text-sm text-red-700">{error}</p>}

      <div className="mb-6 grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
        {includeRepairs && <>
          <StatCard title={t('dashboard.totalRepairs')} value={value(summary?.repairs_total)} detail={t('dashboard.totalRepairsDetail')} icon={ClipboardList} color={theme.primary} soft={theme.soft} colors={colors} />
          <StatCard title={t('dashboard.inProgress')} value={value(summary?.repairs_in_progress)} detail={t('dashboard.inProgressDetail')} icon={Wrench} color="#d97706" soft={dark ? '#422d16' : '#fffbeb'} colors={colors} />
          <StatCard title={t('dashboard.readyForPickup')} value={value(summary?.repairs_ready)} detail={t('dashboard.readyDetail')} icon={CheckCircle2} color="#059669" soft={dark ? '#123b32' : '#ecfdf5'} colors={colors} />
        </>}
        {includeCustomers && <StatCard title={t('dashboard.totalCustomers')} value={value(summary?.total_customers)} detail={t('dashboard.customersDetail')} icon={Users} color="#8b5cf6" soft={dark ? '#352454' : '#f5f3ff'} colors={colors} />}
      </div>

      <div className={`mb-6 grid grid-cols-1 gap-5 ${includeFinance ? 'xl:grid-cols-3' : 'xl:grid-cols-1'}`}>
        {includeFinance && (
          <section className="rounded-2xl border p-5 xl:col-span-2" style={{ background: colors.surface, borderColor: colors.border }}>
            <div className="mb-5 flex flex-wrap items-center justify-between gap-3">
              <div>
                <h3 className="text-sm font-bold">{t('dashboard.revenueOverview')}</h3>
                <p className="mt-1 text-xs" style={{ color: colors.muted }}>{t('dashboard.monthlyRevenue')} · DZD</p>
              </div>
              <div className="flex items-center gap-2 rounded-lg px-3 py-2 text-xs" style={{ background: colors.surfaceAlt, color: colors.muted }}>
                <CalendarDays size={14} />{t('dashboard.last7Months')}
              </div>
            </div>
            <p className="mb-4 text-2xl font-bold">{summary?.total_sales_base_minor === null || summary?.total_sales_base_minor === undefined ? '—' : formatCurrency(summary.total_sales_base_minor, language)}</p>
            <div className="h-[230px] w-full">
              <ResponsiveContainer width="100%" height="100%">
                <AreaChart data={localizedRevenueData}>
                  <defs><linearGradient id="revenueFill" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stopColor={theme.primary} stopOpacity={0.25} /><stop offset="95%" stopColor={theme.primary} stopOpacity={0} /></linearGradient></defs>
                  <CartesianGrid stroke={colors.border} strokeDasharray="3 3" vertical={false} />
                  <XAxis dataKey="month" tick={{ fill: colors.muted, fontSize: 11 }} axisLine={false} tickLine={false} />
                  <YAxis tick={{ fill: colors.muted, fontSize: 10 }} axisLine={false} tickLine={false} width={48} />
                  <Tooltip formatter={(chartValue) => formatCurrency(Number(chartValue), language)} contentStyle={{ background: colors.surface, border: `1px solid ${colors.border}`, borderRadius: 10, color: colors.text }} />
                  <Area type="monotone" dataKey="revenue" stroke={theme.primary} strokeWidth={2.5} fill="url(#revenueFill)" />
                </AreaChart>
              </ResponsiveContainer>
            </div>
          </section>
        )}

        {includeRepairs && (
          <section className="rounded-2xl border p-5" style={{ background: colors.surface, borderColor: colors.border }}>
            <h3 className="text-sm font-bold">{t('dashboard.weeklyActivity')}</h3>
            <p className="mt-1 text-xs" style={{ color: colors.muted }}>{t('dashboard.repairOrdersReceived')}</p>
            <p className="mb-3 mt-4 text-2xl font-bold">{value(summary?.weekly_activity.reduce((sum, day) => sum + day.repair_count, 0))} <span className="text-xs font-medium" style={{ color: colors.muted }}>{t('dashboard.orders')}</span></p>
            <div className="h-[210px] w-full">
              <ResponsiveContainer width="100%" height="100%">
                <BarChart data={localizedRepairData}>
                  <CartesianGrid stroke={colors.border} strokeDasharray="3 3" vertical={false} />
                  <XAxis dataKey="name" tick={{ fill: colors.muted, fontSize: 10 }} axisLine={false} tickLine={false} />
                  <YAxis tick={{ fill: colors.muted, fontSize: 10 }} axisLine={false} tickLine={false} width={25} />
                  <Tooltip contentStyle={{ background: colors.surface, border: `1px solid ${colors.border}`, borderRadius: 10, color: colors.text }} />
                  <Bar dataKey="repairs" fill={theme.primary} radius={[5, 5, 0, 0]} />
                </BarChart>
              </ResponsiveContainer>
            </div>
          </section>
        )}
      </div>

      {includeRepairs && (
        <section className="mb-6 overflow-hidden rounded-2xl border" style={{ background: colors.surface, borderColor: colors.border }}>
          <div className="flex flex-wrap items-center justify-between gap-3 border-b p-5" style={{ borderColor: colors.border }}>
            <div><h3 className="text-sm font-bold">{t('dashboard.recentOrders')}</h3><p className="mt-1 text-xs" style={{ color: colors.muted }}>{t('dashboard.latestActivity')}</p></div>
            <button onClick={() => onNavigate('Repair Orders')} className="text-xs font-semibold hover:underline" style={{ color: theme.primary }}>{t('dashboard.viewAllOrders')}<ArrowUpRight className="ms-1 inline" size={14} /></button>
          </div>
          <div className="overflow-x-auto">
            <table className="w-full min-w-[760px] text-start text-xs">
              <thead style={{ background: colors.surfaceAlt, color: colors.muted }}><tr>{['dashboard.column.orderId','dashboard.column.customer','dashboard.column.device','dashboard.column.problem','dashboard.column.status','dashboard.column.amount'].map(key => <th key={key} className="px-5 py-4 text-start font-semibold">{t(key as TranslationKey)}</th>)}</tr></thead>
              <tbody>
                {filteredRepairs.map(repair => (
                  <tr key={repair.id} className="border-t transition hover:bg-slate-50/50" style={{ borderColor: colors.border }}>
                    <td className="px-5 py-4 font-semibold" style={{ color: theme.primary }}>{repair.job_number}</td>
                    <td className="px-5 py-4 font-semibold">{repair.customer_name}</td>
                    <td className="px-5 py-4" style={{ color: colors.muted }}>{repair.device_label}</td>
                    <td className="px-5 py-4" style={{ color: colors.muted }}>{repair.problem_description}</td>
                    <td className="px-5 py-4"><StatusBadge status={statusLabels[repair.status] ?? repair.status} dark={dark} t={t} /></td>
                    <td className="px-5 py-4 font-semibold">{repair.amount_minor === null ? '—' : formatCurrency(repair.amount_minor, language)}</td>
                  </tr>
                ))}
                {filteredRepairs.length === 0 && <tr><td colSpan={6} className="px-5 py-10 text-center" style={{ color: colors.muted }}>{loading ? t('common.loading') : t('common.noResults')}</td></tr>}
              </tbody>
            </table>
          </div>
        </section>
      )}

      {(includeRepairs || includeInventory) && (
        <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
          {includeRepairs && <MiniCard icon={Clock} title={t('dashboard.pendingDiagnoses')} value={value(summary?.pending_diagnoses)} description={t('dashboard.pendingDiagnosesDescription')} color="#d97706" colors={colors} />}
          {includeInventory && <MiniCard icon={AlertCircle} title={t('dashboard.lowStockAlerts')} value={value(summary?.low_stock_items)} description={t('dashboard.lowStockDescription')} color="#dc2626" colors={colors} />}
          {includeRepairs && <MiniCard icon={CheckCircle2} title={t('dashboard.completedToday')} value={value(summary?.completed_today)} description={t('dashboard.completedTodayDescription')} color="#059669" colors={colors} />}
        </div>
      )}
    </>
  )
}
