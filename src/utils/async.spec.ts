import { describe, expect, it } from 'vitest'
import { mapWithConcurrency } from './async'

function delay(ms: number): Promise<void> {
  return new Promise(resolve => setTimeout(resolve, ms))
}

describe('mapWithConcurrency', () => {
  it('preserves the order of the results', async () => {
    const items = [3, 1, 2]
    const results = await mapWithConcurrency(items, 2, async item => {
      await delay(item * 5)
      return item * 2
    })

    expect(results).toEqual([6, 2, 4])
  })

  it('never runs more workers than the given limit', async () => {
    let running = 0
    let maxRunning = 0

    await mapWithConcurrency(Array.from({ length: 20 }, (_, index) => index), 4, async () => {
      running += 1
      maxRunning = Math.max(maxRunning, running)
      await delay(1)
      running -= 1
      return null
    })

    expect(maxRunning).toBe(4)
  })

  it('passes the index to the mapper and handles an empty list', async () => {
    expect(await mapWithConcurrency([], 4, async () => 'never')).toEqual([])
    expect(await mapWithConcurrency(['a', 'b'], 1, async (_item, index) => index)).toEqual([0, 1])
  })

  it('propagates the errors', async () => {
    await expect(
      mapWithConcurrency([1], 1, async () => {
        throw new Error('boom')
      })
    ).rejects.toThrow('boom')
  })
})