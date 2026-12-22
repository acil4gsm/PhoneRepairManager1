import { useMemo, useState } from 'react'

import {
  themes,
  themeNames,
  type Mode,
  type ThemeName,
  type ThemeColors,
} from '../config/theme'

function readTheme(): ThemeName {
  try {
    const saved = localStorage.getItem('prm-theme')

    const validTheme = themeNames.find(name => name === saved)

    if (validTheme) {
      return validTheme
    }
  } catch {
    // Storage may be unavailable; use the default theme.
  }

  return 'ocean'
}

function readMode(): Mode {
  try {
    return localStorage.getItem('prm-mode') === 'dark'
      ? 'dark'
      : 'light'
  } catch {
    return 'light'
  }
}

export function useAppearance() {
  const [themeName, setThemeName] = useState<ThemeName>(readTheme)
  const [mode, setMode] = useState<Mode>(readMode)

  const theme = themes[themeName]
  const dark = mode === 'dark'

  const colors = useMemo<ThemeColors>(() => ({
    page: dark ? '#0f172a' : '#f5f7fb',
    surface: dark ? '#1e293b' : '#ffffff',
    surfaceAlt: dark ? '#263449' : '#f8fafc',
    text: dark ? '#f1f5f9' : '#172033',
    muted: dark ? '#94a3b8' : '#64748b',
    border: dark ? '#334155' : '#e2e8f0',
  }), [dark])

  function changeTheme(value: ThemeName) {
    setThemeName(value)

    try {
      localStorage.setItem('prm-theme', value)
    } catch {
      // The preference remains active for the current session.
    }
  }

  function changeMode(value: Mode) {
    setMode(value)

    try {
      localStorage.setItem('prm-mode', value)
    } catch {
      // The preference remains active for the current session.
    }
  }

  return {
    themeName,
    mode,
    theme,
    dark,
    colors,
    changeTheme,
    changeMode,
  }
}
