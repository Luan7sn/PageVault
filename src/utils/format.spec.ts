import { describe, expect, it } from 'vitest'
import { formatBytes, formatDurationMs } from './format'

describe('format utilities', () => {
  it('formats byte sizes across B, KB, MB, and GB', () => {
    expect(formatBytes(0)).toBe('0 B')
    expect(formatBytes(-10)).toBe('0 B')
    expect(formatBytes(512)).toBe('512 B')
    expect(formatBytes(2048)).toBe('2.0 KB')
    expect(formatBytes(3 * 1024 * 1024)).toBe('3.00 MB')
    expect(formatBytes(2.5 * 1024 * 1024 * 1024)).toBe('2.50 GB')
  })

  it('formats durations across ms, seconds, minutes, and hours', () => {
    expect(formatDurationMs(-5)).toBe('0ms')
    expect(formatDurationMs(420)).toBe('420ms')
    expect(formatDurationMs(12_400)).toBe('12.4s')
    expect(formatDurationMs(195_000)).toBe('3m 15s')
    expect(formatDurationMs(4_320_000)).toBe('1h 12m')
  })
})
