import en from './translations/en.ts'
import ar from './translations/ar.ts'
import fr from './translations/fr.ts'

import {
  languageMetadata,
  type Language,
  type TranslationKey,
} from './types.ts'

export * from './types.ts'

const dictionaries = {
  en,
  ar,
  fr,
} satisfies Record<Language, Record<TranslationKey, string>>

export function translate(
  language: Language,
  key: TranslationKey,
): string {
  return dictionaries[language][key]
}

export function formatCurrency(
  amount: number,
  language: Language,
): string {
  if (!Number.isFinite(amount)) {
    throw new RangeError('Currency amount must be a finite number.')
  }

  const formattedAmount = new Intl.NumberFormat(languageMetadata[language].locale, {
    minimumFractionDigits: 0,
    maximumFractionDigits: 2,
    useGrouping: true,
  }).format(amount)

  const currencyLabel = language === 'ar' ? 'د.ج' : 'DA'

  return `${formattedAmount} ${currencyLabel}`
}

export function formatDate(
  date: Date,
  language: Language,
  options: Intl.DateTimeFormatOptions = {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  },
): string {
  return new Intl.DateTimeFormat(
    languageMetadata[language].locale,
    options,
  ).format(date)
}
