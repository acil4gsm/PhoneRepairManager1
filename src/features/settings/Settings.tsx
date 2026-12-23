import { CheckCircle2, Moon, Sun } from 'lucide-react'
import BackupPanel from './BackupPanel'
import type { LucideIcon } from 'lucide-react'
import { supportedLanguages, languageMetadata, type Language, type TranslationKey } from '../../app/i18n'

import {
  themes,
  themeNames,
  type Mode,
  type ThemeName,
  type ThemeColors,
} from '../../app/config/theme'

const themeTranslationKeys: Record<ThemeName, TranslationKey> = {
  ocean: 'settings.theme.ocean',
  emerald: 'settings.theme.emerald',
  violet: 'settings.theme.violet',
}

interface SettingsProps {
  themeName: ThemeName
  mode: Mode
  dark: boolean
  colors: ThemeColors
  onThemeChange: (value: ThemeName) => void
  onModeChange: (value: Mode) => void
  language: Language
  onLanguageChange: (value: Language) => void
  t: (key: TranslationKey) => string
  authToken: string | null
  canManageBackup: boolean
}

export default function Settings({
  themeName,
  mode,
  dark,
  colors,
  onThemeChange,
  onModeChange,
  language,
  onLanguageChange,
  t,
  authToken,
  canManageBackup,
}: SettingsProps) {
  return (
    <section className="max-w-4xl">
      <BackupPanel token={authToken} allowed={canManageBackup} colors={colors} t={t} />
      <div
        className="mb-6 rounded-2xl border p-5"
        style={{ background: colors.surface, borderColor: colors.border }}
      >
        <h3 className="text-sm font-bold">{t('settings.language')}</h3>
        <p className="mt-1 text-xs" style={{ color: colors.muted }}>
          {t('settings.languageDescription')}
        </p>
        <div className="mt-4 grid gap-3 sm:grid-cols-3">
          {supportedLanguages.map(code => (
            <button
              key={code}
              type="button"
              onClick={() => onLanguageChange(code)}
              aria-pressed={language === code}
              className="rounded-xl border p-3 text-sm font-semibold transition"
              style={{
                borderColor: language === code ? themes[themeName].primary : colors.border,
                background: language === code ? colors.surfaceAlt : 'transparent',
                color: colors.text,
              }}
            >
              {languageMetadata[code].nativeName}
            </button>
          ))}
        </div>
      </div>

      <div className="mb-6">
        <h3 className="text-xl font-bold">{t('settings.appearance')}</h3>
        <p className="mt-1 text-sm" style={{ color: colors.muted }}>
          {t('settings.appearanceDescription')}
        </p>
      </div>

      <div
        className="mb-6 rounded-2xl border p-5"
        style={{ background: colors.surface, borderColor: colors.border }}
      >
        <h4 className="mb-4 text-sm font-bold">{t('settings.chooseColorTheme')}</h4>

        <div className="grid gap-4 sm:grid-cols-3">
          {themeNames.map(key => (
            <button
              key={key}
              onClick={() => onThemeChange(key)}
              className="rounded-xl border-2 p-3 text-start transition"
              style={{
                borderColor:
                  themeName === key ? themes[key].primary : colors.border,
              }}
              aria-pressed={themeName === key}
            >
              <div className="mb-3 flex h-16 overflow-hidden rounded-lg">
                <div
                  className="w-1/3"
                  style={{ background: themes[key].sidebar }}
                />

                <div
                  className="flex flex-1 flex-col gap-2 p-2"
                  style={{ background: dark ? '#263449' : '#f8fafc' }}
                >
                  <div
                    className="h-2 w-3/4 rounded"
                    style={{ background: themes[key].primary }}
                  />
                  <div className="h-2 w-full rounded bg-slate-300/50" />
                  <div className="h-2 w-2/3 rounded bg-slate-300/50" />
                </div>
              </div>

              <p className="text-sm font-semibold">{t(themeTranslationKeys[key])}</p>

              <p className="mt-1 text-[11px]" style={{ color: colors.muted }}>
                {t(themeName === key ? 'settings.themeSelected' : 'settings.selectTheme')}
              </p>
            </button>
          ))}
        </div>
      </div>

      <div
        className="rounded-2xl border p-5"
        style={{ background: colors.surface, borderColor: colors.border }}
      >
        <h4 className="mb-4 text-sm font-bold">{t('settings.displayMode')}</h4>

        <div className="grid gap-3 sm:grid-cols-2">
          <ModeButton
            active={mode === 'light'}
            label={t("settings.lightMode")}
            description={t("settings.lightModeDescription")}
            icon={Sun}
            onClick={() => onModeChange('light')}
            colors={colors}
          />

          <ModeButton
            active={mode === 'dark'}
            label={t("settings.darkMode")}
            description={t("settings.darkModeDescription")}
            icon={Moon}
            onClick={() => onModeChange('dark')}
            colors={colors}
          />
        </div>

        <p className="mt-4 text-xs" style={{ color: colors.muted }}>
          {t('settings.appearanceSaved')}
        </p>
      </div>
    </section>
  )
}

function ModeButton({
  active,
  label,
  description,
  icon: Icon,
  onClick,
  colors,
}: {
  active: boolean
  label: string
  description: string
  icon: LucideIcon
  onClick: () => void
  colors: ThemeColors
}) {
  return (
    <button
      onClick={onClick}
      aria-pressed={active}
      className="flex items-center gap-3 rounded-xl border p-4 text-start transition"
      style={{
        borderColor: active ? colors.text : colors.border,
        background: active ? colors.surfaceAlt : 'transparent',
      }}
    >
      <Icon size={21} style={{ color: colors.text }} />

      <div>
        <p className="text-sm font-semibold">{label}</p>
        <p className="mt-1 text-[11px]" style={{ color: colors.muted }}>
          {description}
        </p>
      </div>

      {active && <CheckCircle2 className="ms-auto" size={18} />}
    </button>
  )
}
