import { useEffect } from 'react'
import { X } from 'lucide-react'

import type { ThemeColors } from '../config/theme'
import type { TranslationKey } from '../i18n'

interface AboutDialogProps {
  colors: ThemeColors
  t: (key: TranslationKey) => string
  onClose: () => void
}

export default function AboutDialog({ colors, t, onClose }: AboutDialogProps) {
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose()
    }

    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [onClose])

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
      onMouseDown={event => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <section
        aria-labelledby="about-dialog-title"
        aria-modal="true"
        className="relative w-full max-w-md rounded-2xl border p-6 shadow-2xl"
        role="dialog"
        style={{ background: colors.surface, borderColor: colors.border, color: colors.text }}
      >
        <button
          aria-label={t('about.close')}
          autoFocus
          className="absolute end-4 top-4 rounded-lg p-2 transition-colors hover:bg-black/5"
          onClick={onClose}
          style={{ color: colors.muted }}
          type="button"
        >
          <X size={18} />
        </button>

        <div className="pt-2 text-center">
          <div
            aria-hidden="true"
            className="mx-auto mb-4 flex h-14 w-14 items-center justify-center rounded-2xl text-xl font-black"
            style={{ background: colors.surfaceAlt, color: colors.text }}
          >
            V
          </div>

          <h2 className="text-xl font-bold" id="about-dialog-title">
            Phone Repair Manager
          </h2>
          <p className="mt-2 text-sm" style={{ color: colors.muted }}>
            {t('about.versionLabel')}: {t('app.version')}
          </p>

          <div className="my-6 border-t" style={{ borderColor: colors.border }} />

          <p className="text-base font-semibold tracking-wide">Veltrano Digital</p>
          <p className="mt-2 text-sm" style={{ color: colors.muted }}>
            {t('about.developedBy')}
          </p>
          <p className="mt-1 text-xs" style={{ color: colors.muted }}>
            {t('about.productAttribution')}
          </p>
        </div>
      </section>
    </div>
  )
}
