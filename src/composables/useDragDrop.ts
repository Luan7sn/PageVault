import { onMounted, onUnmounted, ref } from 'vue'
import { getCurrentWebview } from '@tauri-apps/api/webview'

export function useDragDrop(onDropPaths: (paths: string[]) => void | Promise<void>) {
  const isDraggingOver = ref(false)
  let unlisten: (() => void) | null = null

  function preventBrowserDrop(event: DragEvent) {
    event.preventDefault()
  }

  onMounted(async () => {
    window.addEventListener('dragover', preventBrowserDrop)
    window.addEventListener('drop', preventBrowserDrop)

    try {
      const webview = getCurrentWebview()
      unlisten = await webview.onDragDropEvent(event => {
        const type = event.payload.type
        if (type === 'enter' || type === 'over') {
          isDraggingOver.value = true
        } else if (type === 'leave') {
          isDraggingOver.value = false
        } else if (type === 'drop') {
          isDraggingOver.value = false
          const paths = event.payload.paths
          if (paths.length > 0) {
            void onDropPaths(paths)
          }
        }
      })
    } catch {
      // Ignore in non-Tauri environments (unit tests / browser preview)
    }
  })

  onUnmounted(() => {
    window.removeEventListener('dragover', preventBrowserDrop)
    window.removeEventListener('drop', preventBrowserDrop)
    if (unlisten) {
      unlisten()
      unlisten = null
    }
  })

  return {
    isDraggingOver
  }
}
