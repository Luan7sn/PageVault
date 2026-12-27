import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  fetchMainstreamMetadataByUrl,
  searchMainstreamMetadata
} from './metadataProviders'

const isTauri = vi.fn(() => true)
const fetchMock = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  isTauri: () => isTauri()
}))

vi.mock('@tauri-apps/plugin-http', () => ({
  fetch: (...args: unknown[]) => fetchMock(...args)
}))

describe('metadataProviders service', () => {
  beforeEach(() => {
    isTauri.mockReset().mockReturnValue(true)
    fetchMock.mockReset()
  })

  it('fetches and normalizes AniList series by URL', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      status: 200,
      json: async () => ({
        data: {
          Media: {
            id: 30002,
            title: { english: 'Berserk' },
            status: 'RELEASING',
            countryOfOrigin: 'JP',
            genres: ['Action']
          }
        }
      })
    })

    const result = await fetchMainstreamMetadataByUrl('https://anilist.co/manga/30002/Berserk/')
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(result?.title).toBe('Berserk')
    expect(result?.status).toBe('Ongoing')
  })

  it('fetches and normalizes MangaDex series by URL', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      status: 200,
      json: async () => ({
        data: {
          id: 'a96676e5-8ae2-425e-b549-7f15dd34a6d8',
          attributes: {
            title: { en: 'Yotsuba&!' },
            status: 'ongoing',
            originalLanguage: 'ja',
            tags: []
          },
          relationships: []
        }
      })
    })

    const result = await fetchMainstreamMetadataByUrl(
      'https://mangadex.org/title/a96676e5-8ae2-425e-b549-7f15dd34a6d8/yotsuba'
    )
    expect(result?.title).toBe('Yotsuba&!')
    expect(result?.provider).toBe('mangadex')
  })

  it('searches MangaUpdates and maps results', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      status: 200,
      json: async () => ({
        results: [
          {
            record: {
              series_id: 88,
              title: 'Vinland Saga',
              year: '2005',
              description: 'Vikings'
            }
          }
        ]
      })
    })

    const results = await searchMainstreamMetadata('mangaupdates', 'Vinland Saga')
    expect(results).toHaveLength(1)
    expect(results[0].title).toBe('Vinland Saga')
    expect(results[0].provider).toBe('mangaupdates')
  })
})
