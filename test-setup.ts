/**
 * Node 22+ / 26 carries a `localStorage` global of its own, which stays
 * `undefined` unless the process was started with `--localstorage-file`. Because
 * it shadows the implementation jsdom provides, the app would crash on the two
 * keys it stores (`lastScanDirectory` and `currentFile`) in every component test.
 *
 * This restores the jsdom `localStorage` (or an in-memory `Storage` fallback if
 * unavailable) onto `globalThis` so all tests exercise the same Web Storage API.
 */
function createMemoryStorage(): Storage {
  const data = new Map<string, string>()
  return {
    get length() {
      return data.size
    },
    clear() {
      data.clear()
    },
    getItem(key: string) {
      return data.get(String(key)) ?? null
    },
    key(index: number) {
      return Array.from(data.keys())[index] ?? null
    },
    removeItem(key: string) {
      data.delete(String(key))
    },
    setItem(key: string, value: string) {
      data.set(String(key), String(value))
    }
  }
}

const jsdomWindow = typeof document !== 'undefined' ? document.defaultView : null
let store: Storage | undefined

try {
  store = jsdomWindow?.localStorage ?? window.localStorage
} catch {
  store = undefined
}

if (!store) {
  store = createMemoryStorage()
}

Object.defineProperty(globalThis, 'localStorage', {
  value: store,
  configurable: true,
  writable: true
})
