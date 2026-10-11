/// <reference types="vite/client" />

// Single file components, so TypeScript accepts an import of a `*.vue` module.
declare module '*.vue' {
  import type { DefineComponent } from 'vue'
  const component: DefineComponent<Record<string, unknown>, Record<string, unknown>, unknown>
  export default component
}

// The tag lists are bundled as plain text and parsed when the app starts.
declare module '*.txt' {
  const content: string
  export default content
}
