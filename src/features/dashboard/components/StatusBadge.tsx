import type { TranslationKey } from '../../../app/i18n'

interface StatusBadgeProps {
  status: string
  dark: boolean
  t: (key: TranslationKey) => string
}

const statusStyles: Record<string, { light: string; dark: string }> = {
  'In Progress': {
    light: 'bg-blue-50 text-blue-700',
    dark: 'bg-blue-950 text-blue-300',
  },
  'Waiting for Parts': {
    light: 'bg-amber-50 text-amber-700',
    dark: 'bg-amber-950 text-amber-300',
  },
  'Ready for Pickup': {
    light: 'bg-emerald-50 text-emerald-700',
    dark: 'bg-emerald-950 text-emerald-300',
  },
  'Under Diagnosis': {
    light: 'bg-violet-50 text-violet-700',
    dark: 'bg-violet-950 text-violet-300',
  },
}

const statusTranslationKeys: Record<string, TranslationKey> = {
  'In Progress': 'dashboard.inProgress',
  'Waiting for Parts': 'status.waitingForParts',
  'Ready for Pickup': 'dashboard.readyForPickup',
  'Under Diagnosis': 'status.underDiagnosis',
}

export default function StatusBadge({ status, dark, t }: StatusBadgeProps) {
  const style =
    statusStyles[status]?.[dark ? 'dark' : 'light'] ??
    'bg-slate-100 text-slate-600'

  const translationKey = statusTranslationKeys[status]

  return (
    <span
      className={`inline-flex whitespace-nowrap rounded-full px-2.5 py-1 text-[10px] font-semibold ${style}`}
    >
      {translationKey ? t(translationKey) : status}
    </span>
  )
}
