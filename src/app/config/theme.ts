export const themeNames = ['ocean', 'emerald', 'violet'] as const

export type ThemeName = typeof themeNames[number]
export type Mode = 'light' | 'dark'

export interface ThemeConfig {
  name: string
  primary: string
  soft: string
  sidebar: string
  accent: string
}

export interface ThemeColors {
  page: string
  surface: string
  surfaceAlt: string
  text: string
  muted: string
  border: string
}

export const themes: Record<ThemeName, ThemeConfig> = {
  ocean: {
    name: 'Ocean Blue',
    primary: '#2563eb',
    soft: '#eff6ff',
    sidebar: '#142b4a',
    accent: '#60a5fa',
  },
  emerald: {
    name: 'Emerald Green',
    primary: '#059669',
    soft: '#ecfdf5',
    sidebar: '#123b32',
    accent: '#34d399',
  },
  violet: {
    name: 'Royal Violet',
    primary: '#7c3aed',
    soft: '#f5f3ff',
    sidebar: '#30204d',
    accent: '#a78bfa',
  },
}
