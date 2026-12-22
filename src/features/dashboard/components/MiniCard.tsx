import type { LucideIcon } from 'lucide-react'

import type { ThemeColors } from '../../../app/config/theme'

interface MiniCardProps {
  icon: LucideIcon
  title: string
  value: string
  description: string
  color: string
  colors: ThemeColors
}

export default function MiniCard({
  icon: Icon,
  title,
  value,
  description,
  color,
  colors,
}: MiniCardProps) {
  return (
    <div
      className="flex items-center gap-4 rounded-2xl border p-5"
      style={{ background: colors.surface, borderColor: colors.border }}
    >
      <div
        className="rounded-xl p-3"
        style={{ background: `${color}15`, color }}
      >
        <Icon size={21} />
      </div>

      <div>
        <p className="text-xs font-medium" style={{ color: colors.muted }}>
          {title}
        </p>
        <p className="mt-1 text-2xl font-bold">{value}</p>
        <p className="mt-1 text-[10px]" style={{ color: colors.muted }}>
          {description}
        </p>
      </div>
    </div>
  )
}
