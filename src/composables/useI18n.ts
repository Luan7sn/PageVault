import { ref } from 'vue'
import { en, type MessageKey, type Messages } from '../i18n/en'
import { ptBR } from '../i18n/ptBR'

export type Locale = 'en' | 'pt-BR'

export const AVAILABLE_LOCALES: readonly { code: Locale; label: string }[] = [
  { code: 'en', label: 'English (EN)' },
  { code: 'pt-BR', label: 'Português (PT-BR)' }
]

const LOCALE_STORAGE_KEY = 'pagevault.locale'

const catalogs: Record<Locale, Messages> = {
  en,
  'pt-BR': ptBR
}

function normalizeLocale(value: string | null | undefined): Locale {
  if (value && value.trim().toLowerCase() === 'pt-br') return 'pt-BR'
  return 'en'
}

function readInitialLocale(): Locale {
  try {
    return normalizeLocale(localStorage.getItem(LOCALE_STORAGE_KEY))
  } catch {
    return 'en'
  }
}

const locale = ref<Locale>(readInitialLocale())

function applyDocumentLang(next: Locale): void {
  if (typeof document !== 'undefined') {
    document.documentElement.lang = next
  }
}

applyDocumentLang(locale.value)

export function setLocale(next: Locale): void {
  const normalized = normalizeLocale(next)
  locale.value = normalized
  applyDocumentLang(normalized)
  try {
    localStorage.setItem(LOCALE_STORAGE_KEY, normalized)
  } catch {
    // Ignore storage errors in restricted environments
  }
}

export function t(key: MessageKey, params?: Record<string, string | number>): string {
  const template = catalogs[locale.value][key] ?? en[key]
  if (!params) return template

  return template.replace(/\{(\w+)\}/g, (_, name: string) =>
    Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : `{${name}}`
  )
}

export function useI18n() {
  return {
    locale,
    setLocale,
    t
  }
}
