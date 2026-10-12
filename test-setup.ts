/**
 * Node 22 and newer carry a `localStorage` global of their own, which stays
 * `undefined` unless the process was started with `--localstorage-file`. Because
 * it shadows the implementation jsdom provides, the app would crash on the two
 * keys it stores (`lastScanDirectory` and `currentFile`) in every component test.
 *
 * This puts the jsdom store back in place, so the tests exercise the same API the
 * app uses in the WebView. `document.defaultView` is the real jsdom window:
 * `globalThis.window` is an alias of the test global, where the Node property
 * shadows the jsdom one.
 */
const jsdomWindow = typeof document !== 'undefined' ? document.defaultView : null
const store = jsdomWindow?.localStorage ?? window.localStorage

if (store && typeof globalThis.localStorage === 'undefined') {
  Object.defineProperty(globalThis, 'localStorage', {
    value: store,
    configurable: true,
    writable: true
  })
}
