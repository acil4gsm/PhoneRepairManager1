import type en from './translations/en.ts'

export const supportedLanguages = ['en', 'ar', 'fr'] as const

export type Language = typeof supportedLanguages[number]

export type TranslationKey = keyof typeof en

export type Direction = 'ltr' | 'rtl'

export const languageMetadata: Record<
  Language,
  {
    locale: string
    direction: Direction
    nativeName: string
  }
> = {
  en: {
    locale: 'en-US',
    direction: 'ltr',
    nativeName: 'English',
  },
  ar: {
    locale: 'ar-DZ',
    direction: 'rtl',
    nativeName: 'العربية',
  },
  fr: {
    locale: 'fr-FR',
    direction: 'ltr',
    nativeName: 'Français',
  },
}
