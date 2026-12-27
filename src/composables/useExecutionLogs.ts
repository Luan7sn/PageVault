import { computed, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'

export type LogLevel = 'ERROR' | 'WARN' | 'INFO' | 'DEBUG' | 'TRACE'
export type LogFilterLevel = 'all' | 'error' | 'warn' | 'info'

export interface LogEntry {
  timestamp: string
  level: string
  target: string
  message: string
  raw: string
}

export interface LogViewerPayload {
  logDir: string
  logFilePath: string | null
  totalLines: number
  errorCount: number
  warnCount: number
  entries: LogEntry[]
}

const MAX_SESSION_ENTRIES = 100

const payload = ref<LogViewerPayload | null>(null)
const sessionEntries = ref<LogEntry[]>([])
const isLoading = ref(false)
const logError = ref<string | null>(null)
const levelFilter = ref<LogFilterLevel>('all')
const searchQuery = ref('')

function formatTimestampNow(): string {
  const now = new Date()
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())} ${pad(now.getHours())}:${pad(now.getMinutes())}:${pad(now.getSeconds())}`
}

export function appendSessionLog(level: LogLevel, target: string, message: string): void {
  const timestamp = formatTimestampNow()
  const entry: LogEntry = {
    timestamp,
    level,
    target,
    message,
    raw: `[${timestamp}][${target}][${level}] ${message}`
  }
  sessionEntries.value = [entry, ...sessionEntries.value].slice(0, MAX_SESSION_ENTRIES)
}

const fileEntries = computed(() => payload.value?.entries ?? [])

const mergedEntries = computed<LogEntry[]>(() => {
  if (fileEntries.value.length > 0) {
    return fileEntries.value
  }
  return sessionEntries.value
})

const errorCount = computed(() => {
  if (payload.value) return payload.value.errorCount
  return sessionEntries.value.filter(e => e.level === 'ERROR').length
})

const warnCount = computed(() => {
  if (payload.value) return payload.value.warnCount
  return sessionEntries.value.filter(e => e.level === 'WARN').length
})

const filteredEntries = computed(() => {
  const query = searchQuery.value.trim().toLowerCase()
  return mergedEntries.value.filter(entry => {
    if (levelFilter.value !== 'all' && entry.level.toLowerCase() !== levelFilter.value) {
      return false
    }
    if (query) {
      const hay = `${entry.message} ${entry.target} ${entry.timestamp}`.toLowerCase()
      if (!hay.includes(query)) return false
    }
    return true
  })
})

export function useExecutionLogs() {
  async function loadLogs(maxLines = 500): Promise<void> {
    isLoading.value = true
    logError.value = null
    try {
      const result = await invoke<LogViewerPayload>('read_app_logs', {
        maxLines,
        levelFilter: null
      })
      payload.value = result
    } catch (err) {
      logError.value = err instanceof Error ? err.message : String(err)
    } finally {
      isLoading.value = false
    }
  }

  async function clearLogs(): Promise<void> {
    logError.value = null
    try {
      await invoke('clear_app_logs')
      sessionEntries.value = []
      await loadLogs()
    } catch (err) {
      logError.value = err instanceof Error ? err.message : String(err)
    }
  }

  async function openLogsFolder(): Promise<void> {
    try {
      await invoke('open_logs_folder')
    } catch (err) {
      logError.value = err instanceof Error ? err.message : String(err)
    }
  }

  function resetLogsState(): void {
    payload.value = null
    sessionEntries.value = []
    isLoading.value = false
    logError.value = null
    levelFilter.value = 'all'
    searchQuery.value = ''
  }

  return {
    payload,
    sessionEntries,
    filteredEntries,
    errorCount,
    warnCount,
    isLoading,
    logError,
    levelFilter,
    searchQuery,
    loadLogs,
    clearLogs,
    openLogsFolder,
    resetLogsState
  }
}
