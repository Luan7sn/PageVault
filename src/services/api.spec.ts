import { beforeEach, describe, expect, it, vi } from 'vitest'
import { EHENTAI_BATCH_LIMIT, requestMetadata, requestMetadataBatch } from './api'

const isTauri = vi.fn(() => true)
const fetchMock = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  isTauri: () => isTauri()
}))

vi.mock('@tauri-apps/plugin-http', () => ({
  fetch: (...args: unknown[]) => fetchMock(...args)
}))

function okJsonResponse(body: unknown) {
  return {
    ok: true,
    status: 200,
    json: async () => body
  }
}

describe('E-Hentai API batching', () => {
  beforeEach(() => {
    isTauri.mockReset().mockReturnValue(true)
    fetchMock.mockReset()
  })

  it('sends multiple [gid, token] pairs in a single gidlist POST request', async () => {
    const gmetadata = [
      { gid: 100, token: 'aaa', title: 'First', tags: ['female:ahegao'] },
      { gid: 200, token: 'bbb', title: 'Second', tags: ['artist:hayashi'] }
    ]
    fetchMock.mockResolvedValueOnce(okJsonResponse({ gmetadata }))

    const result = await requestMetadataBatch([
      { gid: 100, token: 'aaa' },
      { gid: 200, token: 'bbb' }
    ])

    expect(fetchMock).toHaveBeenCalledTimes(1)
    const [url, init] = fetchMock.mock.calls[0]
    expect(url).toBe('https://api.e-hentai.org/api.php')
    expect(init.method).toBe('POST')
    expect(JSON.parse(init.body)).toEqual({
      method: 'gdata',
      gidlist: [
        [100, 'aaa'],
        [200, 'bbb']
      ],
      namespace: 1
    })
    expect(result).toEqual(gmetadata)
  })

  it('chunks requests exceeding 25 galleries sequentially and concatenates results', async () => {
    const targets = Array.from({ length: EHENTAI_BATCH_LIMIT + 2 }, (_, index) => ({
      gid: 1000 + index,
      token: `tok${index}`
    }))

    const firstChunk = targets.slice(0, EHENTAI_BATCH_LIMIT).map(t => ({ ...t, tags: [] }))
    const secondChunk = targets.slice(EHENTAI_BATCH_LIMIT).map(t => ({ ...t, tags: [] }))

    fetchMock
      .mockResolvedValueOnce(okJsonResponse({ gmetadata: firstChunk }))
      .mockResolvedValueOnce(okJsonResponse({ gmetadata: secondChunk }))

    const result = await requestMetadataBatch(targets)

    expect(fetchMock).toHaveBeenCalledTimes(2)
    expect(JSON.parse(fetchMock.mock.calls[0][1].body).gidlist).toHaveLength(EHENTAI_BATCH_LIMIT)
    expect(JSON.parse(fetchMock.mock.calls[1][1].body).gidlist).toHaveLength(2)
    expect(result).toHaveLength(EHENTAI_BATCH_LIMIT + 2)
    expect(result[0].gid).toBe(1000)
    expect(result[EHENTAI_BATCH_LIMIT + 1].gid).toBe(1000 + EHENTAI_BATCH_LIMIT + 1)
  })

  it('returns an empty array without calling fetch when targets is empty', async () => {
    const result = await requestMetadataBatch([])

    expect(result).toEqual([])
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('throws when not running inside Tauri', async () => {
    isTauri.mockReturnValue(false)

    await expect(requestMetadataBatch([{ gid: 1, token: 'abc' }])).rejects.toThrow(
      'The E-Hentai metadata extraction is only available in the desktop app.'
    )
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('throws on non-OK HTTP status or missing gmetadata array', async () => {
    fetchMock.mockResolvedValueOnce({ ok: false, status: 503 })
    await expect(requestMetadataBatch([{ gid: 1, token: 'abc' }])).rejects.toThrow(
      'The E-Hentai API answered with status 503.'
    )

    fetchMock.mockResolvedValueOnce(okJsonResponse({}))
    await expect(requestMetadataBatch([{ gid: 1, token: 'abc' }])).rejects.toThrow(
      'The E-Hentai API returned an empty response.'
    )
  })

  it('preserves per-gallery error entries in batch while requestMetadata rejects on error or empty response', async () => {
    const errEntry = { gid: 1, token: 'bad', error: 'Key missing, or incorrect key provided.' }
    const okEntry = { gid: 2, token: 'good', title: 'Valid', tags: [] }
    fetchMock.mockResolvedValueOnce(okJsonResponse({ gmetadata: [errEntry, okEntry] }))

    const batchResult = await requestMetadataBatch([
      { gid: 1, token: 'bad' },
      { gid: 2, token: 'good' }
    ])
    expect(batchResult).toEqual([errEntry, okEntry])

    fetchMock.mockResolvedValueOnce(okJsonResponse({ gmetadata: [errEntry] }))
    await expect(requestMetadata(1, 'bad')).rejects.toThrow(
      'Key missing, or incorrect key provided.'
    )

    fetchMock.mockResolvedValueOnce(okJsonResponse({ gmetadata: [] }))
    await expect(requestMetadata(1, 'empty')).rejects.toThrow(
      'The E-Hentai API returned an empty response.'
    )
  })
})
