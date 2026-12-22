import { useCallback, useEffect, useState } from 'react'

import {
  languageMetadata,
  supportedLanguages,
  translate,
  type Language,
  type TranslationKey,
} from '../i18n'

const STORAGE_KEY = 'prm-language'

function readLanguage(): Language {
  try {
    const saved = localStorage.getItem(STORAGE_KEY)

    if (
      saved &&
      supportedLanguages.includes(saved as Language)
    ) {
      return saved as Language
    }
  } catch {
    // Storage may be unavailable; use English.
  }

  return 'en'
}

export function useLocalization() {
  const [language, setLanguage] = useState<Language>(readLanguage)

  const direction = languageMetadata[language].direction
  const locale = languageMetadata[language].locale

  useEffect(() => {
    const metadata = languageMetadata[language]

    document.documentElement.lang = language
    document.documentElement.dir = metadata.direction

    try {
      localStorage.setItem(STORAGE_KEY, language)
    } catch {
      // The preference remains active for the current session.
    }
  }, [language])

  const changeLanguage = useCallback((value: Language) => {
    setLanguage(value)
  }, [])

  const t = useCallback(
    (key: TranslationKey) => translate(language, key),
    [language],
  )

  return {
    language,
    direction,
    locale,
    changeLanguage,
    t,
  }
}
