import { useMemo } from 'react'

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
import { repairData, revenueData, repairs } from './data'
import {
  getWeekdayLabels,
  getWeekdayOrder,
  type BusinessCalendarSettings,
} from '../../app/config/calendar'
import MiniCard from './components/MiniCard'
import StatCard from './components/StatCard'
import StatusBadge from './components/StatusBadge'

interface DashboardProps {
  theme: ThemeConfig
  colors: ThemeColors
  dark: boolean
  search: string
  language: Language
  calendarSettings: BusinessCalendarSettings
  t: (key: TranslationKey) => string
  onNavigate: (page: PageId) => void
}

const problemTranslationKeys: Record<string, TranslationKey> = {
  'Screen replacement': 'problem.screenReplacement',
  'Battery issue': 'problem.batteryIssue',
  'Charging port': 'problem.chargingPort',
  'Software problem': 'problem.softwareProblem',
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
}: DashboardProps) {
  const locale = languageMetadata[language].locale

  const filteredRepairs = useMemo(() => {
    const query = search.trim().toLocaleLowerCase(locale)

    if (!query) return repairs

    return repairs.filter(repair => {
      const problemKey = problemTranslationKeys[repair.problem]
      const searchableText = [
        repair.id,
        repair.customer,
        repair.device,
        problemKey ? t(problemKey) : repair.problem,
      ]

      return searchableText.some(value =>
        value.toLocaleLowerCase(locale).includes(query)
      )
    })
  }, [search, locale, t])

  const chartMonths = useMemo(() => {
    const formatter = new Intl.DateTimeFormat(locale, { month: 'short', timeZone: 'UTC' })
    return revenueData.map(item =>
      formatter.format(new Date(Date.UTC(2026, item.monthIndex, 1)))
    )
  }, [locale])

  const chartWeekdays = useMemo(
    () => getWeekdayLabels(locale, calendarSettings.weekStartDay),
    [locale, calendarSettings.weekStartDay],
  )

  const localizedRevenueData = revenueData.map((item, index) => ({
    ...item,
    month: chartMonths[index],
  }))

  const localizedRepairData = getWeekdayOrder(calendarSettings.weekStartDay).map(
    (weekday, index) => ({
      weekday,
      name: chartWeekdays[index],
      repairs: repairData.find(item => item.weekday === weekday)?.repairs ?? 0,
    }),
  )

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
          <h3 className="text-2xl font-bold tracking-tight">
            {t('dashboard.overview')}
          </h3>
          <p className="mt-1 text-sm" style={{ color: colors.muted }}>
            {t('dashboard.welcome')}
          </p>
        </div>

        <button
          onClick={() => onNavigate('Repair Orders')}
          className="flex items-center gap-2 rounded-xl px-4 py-3 text-sm font-semibold text-white shadow-sm transition hover:opacity-90"
          style={{ background: theme.primary }}
        >
          <Plus size={17} />
          {t('dashboard.newRepairOrder')}
        </button>
      </div>

      <div className="mb-6 grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <StatCard
          title={t('dashboard.totalRepairs')}
          value="128"
          detail={t('dashboard.totalRepairsDetail')}
          icon={ClipboardList}
          color={theme.primary}
          soft={theme.soft}
          colors={colors}
          trend="up"
        />
        <StatCard
          title={t('dashboard.inProgress')}
          value="24"
          detail={t('dashboard.inProgressDetail')}
          icon={Wrench}
          color="#d97706"
          soft={dark ? '#422d16' : '#fffbeb'}
          colors={colors}
        />
        <StatCard
          title={t('dashboard.readyForPickup')}
          value="12"
          detail={t('dashboard.readyDetail')}
          icon={CheckCircle2}
          color="#059669"
          soft={dark ? '#123b32' : '#ecfdf5'}
          colors={colors}
        />
        <StatCard
          title={t('dashboard.totalCustomers')}
          value="86"
          detail={t('dashboard.customersDetail')}
          icon={Users}
          color="#8b5cf6"
          soft={dark ? '#352454' : '#f5f3ff'}
          colors={colors}
          trend="up"
        />
      </div>

      <div className="mb-6 grid grid-cols-1 gap-5 xl:grid-cols-3">
        <section
          className="rounded-2xl border p-5 xl:col-span-2"
          style={{ background: colors.surface, borderColor: colors.border }}
        >
          <div className="mb-5 flex flex-wrap items-center justify-between gap-3">
            <div>
              <h3 className="text-sm font-bold">{t('dashboard.revenueOverview')}</h3>
              <p className="mt-1 text-xs" style={{ color: colors.muted }}>
                {t('dashboard.monthlyRevenue')} · DZD
              </p>
            </div>
            <div
              className="flex items-center gap-2 rounded-lg px-3 py-2 text-xs"
              style={{ background: colors.surfaceAlt, color: colors.muted }}
            >
              <CalendarDays size={14} />
              {t('dashboard.last7Months')}
            </div>
          </div>

          <p className="mb-4 text-2xl font-bold">
            {formatCurrency(340000, language)}
          </p>

          <div className="h-[230px] w-full">
            <ResponsiveContainer width="100%" height="100%">
              <AreaChart data={localizedRevenueData}>
                <defs>
                  <linearGradient id="revenueFill" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stopColor={theme.primary} stopOpacity={0.25} />
                    <stop offset="95%" stopColor={theme.primary} stopOpacity={0} />
                  </linearGradient>
                </defs>
                <CartesianGrid stroke={colors.border} strokeDasharray="3 3" vertical={false} />
                <XAxis dataKey="month" tick={{ fill: colors.muted, fontSize: 11 }} axisLine={false} tickLine={false} />
                <YAxis tick={{ fill: colors.muted, fontSize: 10 }} axisLine={false} tickLine={false} width={48} />
                <Tooltip
                  formatter={(value) => formatCurrency(Number(value), language)}
                  contentStyle={{
                    background: colors.surface,
                    border: `1px solid ${colors.border}`,
                    borderRadius: 10,
                    color: colors.text,
                  }}
                />
                <Area type="monotone" dataKey="revenue" stroke={theme.primary} strokeWidth={2.5} fill="url(#revenueFill)" />
              </AreaChart>
            </ResponsiveContainer>
          </div>
        </section>

        <section
          className="rounded-2xl border p-5"
          style={{ background: colors.surface, borderColor: colors.border }}
        >
          <h3 className="text-sm font-bold">{t('dashboard.weeklyActivity')}</h3>
          <p className="mt-1 text-xs" style={{ color: colors.muted }}>
            {t('dashboard.repairOrdersReceived')}
          </p>
          <p className="mb-3 mt-4 text-2xl font-bold">
            79 <span className="text-xs font-medium" style={{ color: colors.muted }}>
              {t('dashboard.orders')}
            </span>
          </p>

          <div className="h-[210px] w-full">
            <ResponsiveContainer width="100%" height="100%">
              <BarChart data={localizedRepairData}>
                <CartesianGrid stroke={colors.border} strokeDasharray="3 3" vertical={false} />
                <XAxis dataKey="name" tick={{ fill: colors.muted, fontSize: 10 }} axisLine={false} tickLine={false} />
                <YAxis tick={{ fill: colors.muted, fontSize: 10 }} axisLine={false} tickLine={false} width={25} />
                <Tooltip
                  contentStyle={{
                    background: colors.surface,
                    border: `1px solid ${colors.border}`,
                    borderRadius: 10,
                    color: colors.text,
                  }}
                />
                <Bar dataKey="repairs" fill={theme.primary} radius={[5, 5, 0, 0]} />
              </BarChart>
            </ResponsiveContainer>
          </div>
        </section>
      </div>

      <section
        className="mb-6 overflow-hidden rounded-2xl border"
        style={{ background: colors.surface, borderColor: colors.border }}
      >
        <div
          className="flex flex-wrap items-center justify-between gap-3 border-b p-5"
          style={{ borderColor: colors.border }}
        >
          <div>
            <h3 className="text-sm font-bold">{t('dashboard.recentOrders')}</h3>
            <p className="mt-1 text-xs" style={{ color: colors.muted }}>
              {t('dashboard.latestActivity')}
            </p>
          </div>
          <button
            onClick={() => onNavigate('Repair Orders')}
            className="text-xs font-semibold hover:underline"
            style={{ color: theme.primary }}
          >
            {t('dashboard.viewAllOrders')}
            <ArrowUpRight className="ms-1 inline" size={14} />
          </button>
        </div>

        <div className="overflow-x-auto">
          <table className="w-full min-w-[760px] text-start text-xs">
            <thead style={{ background: colors.surfaceAlt, color: colors.muted }}>
              <tr>
                {[
                  'dashboard.column.orderId',
                  'dashboard.column.customer',
                  'dashboard.column.device',
                  'dashboard.column.problem',
                  'dashboard.column.status',
                  'dashboard.column.amount',
                ].map(key => (
                  <th key={key} className="px-5 py-4 text-start font-semibold">
                    {t(key as TranslationKey)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {filteredRepairs.map(repair => (
                <tr
                  key={repair.id}
                  className="border-t transition hover:bg-slate-50/50"
                  style={{ borderColor: colors.border }}
                >
                  <td className="px-5 py-4 font-semibold" style={{ color: theme.primary }}>
                    {repair.id}
                  </td>
                  <td className="px-5 py-4 font-semibold">{repair.customer}</td>
                  <td className="px-5 py-4" style={{ color: colors.muted }}>
                    {repair.device}
                  </td>
                  <td className="px-5 py-4" style={{ color: colors.muted }}>
                    {t(problemTranslationKeys[repair.problem])}
                  </td>
                  <td className="px-5 py-4">
                    <StatusBadge status={repair.status} dark={dark} t={t} />
                  </td>
                  <td className="px-5 py-4 font-semibold">
                    {formatCurrency(repair.amount, language)}
                  </td>
                </tr>
              ))}

              {filteredRepairs.length === 0 && (
                <tr>
                  <td
                    colSpan={6}
                    className="px-5 py-10 text-center"
                    style={{ color: colors.muted }}
                  >
                    {t('common.noResults')}
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </section>

      <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
        <MiniCard
          icon={Clock}
          title={t('dashboard.pendingDiagnoses')}
          value="8"
          description={t('dashboard.pendingDiagnosesDescription')}
          color="#d97706"
          colors={colors}
        />
        <MiniCard
          icon={AlertCircle}
          title={t('dashboard.lowStockAlerts')}
          value="3"
          description={t('dashboard.lowStockDescription')}
          color="#dc2626"
          colors={colors}
        />
        <MiniCard
          icon={CheckCircle2}
          title={t('dashboard.completedToday')}
          value="6"
          description={t('dashboard.completedTodayDescription')}
          color="#059669"
          colors={colors}
        />
      </div>
    </>
  )
}
