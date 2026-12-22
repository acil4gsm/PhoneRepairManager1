import type { LucideIcon } from 'lucide-react'
import { ArrowDownRight, ArrowUpRight } from 'lucide-react'

import type { ThemeColors } from '../../../app/config/theme'

interface StatCardProps {
  title: string
  value: string
  detail: string
  icon: LucideIcon
  color: string
  soft: string
  colors: ThemeColors
  trend?: 'up' | 'down'
}

export default function StatCard({
  title,
  value,
  detail,
  icon: Icon,
  color,
  soft,
  colors,
  trend,
}: StatCardProps) {
  return (
    <div
      className="rounded-2xl border p-5 shadow-sm transition hover:-translate-y-0.5 hover:shadow-md"
      style={{ background: colors.surface, borderColor: colors.border }}
    >
      <div className="flex items-center justify-between">
        <p className="text-xs font-medium" style={{ color: colors.muted }}>
          {title}
        </p>

        <div className="rounded-xl p-2.5" style={{ background: soft, color }}>
          <Icon size={20} />
        </div>
      </div>

      <p className="mt-4 text-3xl font-bold tracking-tight">{value}</p>

      <div
        className="mt-2 flex items-center gap-1 text-[10px]"
        style={{ color: colors.muted }}
      >
        {trend === 'up' && (
          <ArrowUpRight size={13} className="text-emerald-500" />
        )}
        {trend === 'down' && (
          <ArrowDownRight size={13} className="text-red-500" />
        )}
        {detail}
      </div>
    </div>
  )
}
