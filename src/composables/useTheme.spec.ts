import { beforeEach, describe, expect, it } from 'vitest'
import { THEME_STORAGE_KEY, useTheme } from './useTheme'

describe('useTheme', () => {
  beforeEach(() => {
    localStorage.clear()
    useTheme().setTheme('dark')
  })

  it('defaults to dark and applies dataset + colorScheme on switch', () => {
    const { theme, setTheme, toggleTheme } = useTheme()
    expect(theme.value).toBe('dark')
    expect(document.documentElement.dataset.theme).toBe('dark')
    expect(document.documentElement.style.colorScheme).toBe('dark')

    setTheme('light')
    expect(theme.value).toBe('light')
    expect(document.documentElement.dataset.theme).toBe('light')
    expect(document.documentElement.style.colorScheme).toBe('light')
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('light')

    expect(toggleTheme()).toBe('dark')
    expect(theme.value).toBe('dark')
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
  })
})
