import { beforeEach, describe, expect, it, vi } from 'vitest'
import { en } from '../i18n/en'
import { ptBR } from '../i18n/ptBR'

async function freshI18n() {
  return await import('./useI18n')
}

describe('useI18n', () => {
  beforeEach(() => {
    localStorage.clear()
    vi.resetModules()
  })

  it('defaults to English and switches to Portuguese (PT-BR) with persistence', async () => {
    const { useI18n } = await freshI18n()
    const { locale, setLocale, t } = useI18n()

    expect(locale.value).toBe('en')
    expect(t('scanner.title')).toBe('Library Scanner')

    setLocale('pt-BR')
    expect(locale.value).toBe('pt-BR')
    expect(t('scanner.title')).toBe('Scanner da Biblioteca')
    expect(localStorage.getItem('pagevault.locale')).toBe('pt-BR')
    expect(document.documentElement.lang).toBe('pt-BR')
  })

  it('interpolates parameters cleanly in both languages', async () => {
    const { useI18n } = await freshI18n()
    const { setLocale, t } = useI18n()

    expect(t('scanner.seriesFound', { count: 12 })).toBe('12 series found')

    setLocale('pt-BR')
    expect(t('scanner.seriesFound', { count: 12 })).toBe('12 série(s) encontrada(s)')
  })

  it('keeps 100% key parity between EN and PT-BR dictionaries', () => {
    const enKeys = Object.keys(en).sort()
    const ptKeys = Object.keys(ptBR).sort()
    expect(ptKeys).toEqual(enKeys)
  })
})
