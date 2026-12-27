import { onMounted, onUnmounted } from 'vue'
import type { MessageKey } from '../i18n/en'

export interface ShortcutDefinition {
  keys: string
  labelKey: MessageKey
  group: 'navigation' | 'library'
}

export const SHORTCUT_DEFINITIONS: readonly ShortcutDefinition[] = [
  { keys: 'Ctrl + 1', labelKey: 'shortcuts.nav.library', group: 'navigation' },
  { keys: 'Ctrl + 2', labelKey: 'shortcuts.nav.duplicates', group: 'navigation' },
  { keys: 'Ctrl + 3', labelKey: 'shortcuts.nav.integrity', group: 'navigation' },
  { keys: 'Ctrl + ,', labelKey: 'shortcuts.nav.settings', group: 'navigation' },
  { keys: 'Ctrl + L', labelKey: 'shortcuts.nav.logs', group: 'navigation' },
  { keys: '?', labelKey: 'shortcuts.nav.help', group: 'navigation' },
  { keys: 'Esc', labelKey: 'shortcuts.nav.close', group: 'navigation' },
  { keys: 'Ctrl + K  /  /', labelKey: 'shortcuts.lib.search', group: 'library' },
  { keys: 'Ctrl + R', labelKey: 'shortcuts.lib.rescan', group: 'library' },
  { keys: 'Ctrl + O', labelKey: 'shortcuts.lib.selectDir', group: 'library' },
  { keys: 'Ctrl + B', labelKey: 'shortcuts.lib.simulator', group: 'library' },
  { keys: 'Ctrl + Shift + Q', labelKey: 'shortcuts.lib.queue', group: 'library' }
]

export function isEditableTarget(target: EventTarget | null): boolean {
  if (!target || !(target instanceof HTMLElement)) return false
  const tag = target.tagName.toUpperCase()
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true
  return target.isContentEditable
}

export interface ShortcutHandlers {
  onTabLibrary: () => void
  onTabDuplicates: () => void
  onTabIntegrity: () => void
  onOpenSettings: () => void
  onOpenLogs: () => void
  onOpenShortcuts: () => void
  onFocusSearch: () => void
  onRescan: () => void
  onSelectDirectory: () => void
  onOpenSimulator: () => void
  onOpenQueue: () => void
  onEscape: () => void
}

export function useKeyboardShortcuts(handlers: ShortcutHandlers): void {
  function handleKeydown(event: KeyboardEvent) {
    const key = event.key.toLowerCase()
    const mod = event.ctrlKey || event.metaKey
    const editable = isEditableTarget(event.target)

    if (key === 'escape') {
      handlers.onEscape()
      return
    }

    if (mod && !event.altKey) {
      if (key === '1') {
        event.preventDefault()
        handlers.onTabLibrary()
        return
      }
      if (key === '2') {
        event.preventDefault()
        handlers.onTabDuplicates()
        return
      }
      if (key === '3') {
        event.preventDefault()
        handlers.onTabIntegrity()
        return
      }
      if (key === ',') {
        event.preventDefault()
        handlers.onOpenSettings()
        return
      }
      if (key === 'l') {
        event.preventDefault()
        handlers.onOpenLogs()
        return
      }
      if (key === 'k') {
        event.preventDefault()
        handlers.onFocusSearch()
        return
      }
      if (key === 'r') {
        event.preventDefault()
        handlers.onRescan()
        return
      }
      if (key === 'o') {
        event.preventDefault()
        handlers.onSelectDirectory()
        return
      }
      if (key === 'b') {
        event.preventDefault()
        handlers.onOpenSimulator()
        return
      }
      if (key === 'q' && event.shiftKey) {
        event.preventDefault()
        handlers.onOpenQueue()
        return
      }
    }

    if (!mod && !event.altKey && !editable) {
      if (event.key === '/') {
        event.preventDefault()
        handlers.onFocusSearch()
      } else if (event.key === '?') {
        event.preventDefault()
        handlers.onOpenShortcuts()
      }
    }
  }

  onMounted(() => {
    window.addEventListener('keydown', handleKeydown)
  })

  onUnmounted(() => {
    window.removeEventListener('keydown', handleKeydown)
  })
}
