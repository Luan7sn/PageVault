import { ref } from 'vue'

export type ThemeMode = 'dark' | 'light'

export const THEME_STORAGE_KEY = 'pagevault.theme'

function normalizeTheme(value: string | null | undefined): ThemeMode {
  if (value && value.trim().toLowerCase() === 'light') return 'light'
  return 'dark'
}

function readInitialTheme(): ThemeMode {
  try {
    return normalizeTheme(localStorage.getItem(THEME_STORAGE_KEY))
  } catch {
    return 'dark'
  }
}

const theme = ref<ThemeMode>(readInitialTheme())

function applyThemeToDocument(next: ThemeMode): void {
  if (typeof document === 'undefined') return
  document.documentElement.dataset.theme = next
  document.documentElement.style.colorScheme = next
}

applyThemeToDocument(theme.value)

export function setTheme(next: ThemeMode): void {
  const normalized = normalizeTheme(next)
  theme.value = normalized
  applyThemeToDocument(normalized)
  try {
    localStorage.setItem(THEME_STORAGE_KEY, normalized)
  } catch {
    // Ignore storage errors in restricted environments
  }
}

export function toggleTheme(): ThemeMode {
  const next: ThemeMode = theme.value === 'dark' ? 'light' : 'dark'
  setTheme(next)
  return next
}

export function useTheme() {
  return {
    theme,
    setTheme,
    toggleTheme
  }
}
