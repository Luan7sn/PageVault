import { isTauri } from '@tauri-apps/api/core'
import { fetch } from '@tauri-apps/plugin-http'
import {
  detectMainstreamUrl,
  normalizeAniListMedia,
  normalizeMangaDexManga,
  normalizeMangaUpdatesSeries,
  stripHtml,
  type AniListMediaPayload,
  type MainstreamProviderId,
  type MainstreamSearchResult,
  type MangaDexMangaPayload,
  type MangaUpdatesSeriesPayload,
  type NormalizedSeriesMetadata
} from '../utils/mainstreamMetadata'

const ANILIST_ENDPOINT = 'https://graphql.anilist.co'
const MANGADEX_ENDPOINT = 'https://api.mangadex.org'
const MANGAUPDATES_ENDPOINT = 'https://api.mangaupdates.com/v1'
const REQUEST_TIMEOUT_MS = 15_000

const ANILIST_FIELDS = `
  id
  siteUrl
  title { english romaji native }
  description(asHtml: false)
  status
  countryOfOrigin
  genres
  tags { name isMediaSpoiler }
  staff(sort: RELEVANCE, perPage: 10) {
    edges {
      role
      node { name { full } }
    }
  }
`

function ensureDesktop(): void {
  if (!isTauri()) {
    throw new Error('Metadata lookup is only available in the desktop app.')
  }
}

async function fetchJson<T>(url: string, init?: RequestInit): Promise<T> {
  ensureDesktop()
  const controller = new AbortController()
  const timeout = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS)

  try {
    const response = await fetch(url, { ...init, signal: controller.signal })
    if (!response.ok) {
      throw new Error(`Provider answered with status ${response.status}.`)
    }
    return (await response.json()) as T
  } finally {
    clearTimeout(timeout)
  }
}

export async function fetchAniListById(id: number): Promise<NormalizedSeriesMetadata> {
  const query = `query ($id: Int) { Media(id: $id, type: MANGA) { ${ANILIST_FIELDS} } }`
  const body = await fetchJson<{ data?: { Media?: AniListMediaPayload } }>(ANILIST_ENDPOINT, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
    body: JSON.stringify({ query, variables: { id } })
  })

  if (!body.data?.Media) {
    throw new Error('AniList returned no matching manga.')
  }
  return normalizeAniListMedia(body.data.Media)
}

export async function searchAniList(search: string): Promise<MainstreamSearchResult[]> {
  const query = `query ($search: String) {
    Page(page: 1, perPage: 8) {
      media(search: $search, type: MANGA, sort: SEARCH_MATCH) {
        id
        siteUrl
        title { english romaji native }
        status
        startDate { year }
      }
    }
  }`
  const body = await fetchJson<{
    data?: {
      Page?: {
        media?: (AniListMediaPayload & { startDate?: { year?: number | null } | null })[]
      }
    }
  }>(ANILIST_ENDPOINT, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
    body: JSON.stringify({ query, variables: { search } })
  })

  return (body.data?.Page?.media ?? []).map(item => ({
    provider: 'anilist',
    id: String(item.id),
    title: item.title?.english?.trim() || item.title?.romaji?.trim() || item.title?.native?.trim() || `#${item.id}`,
    subtitle: item.title?.romaji?.trim() || '',
    year: item.startDate?.year ?? null,
    status: item.status ?? undefined,
    url: item.siteUrl?.trim() || `https://anilist.co/manga/${item.id}`
  }))
}

export async function fetchMangaDexById(id: string): Promise<NormalizedSeriesMetadata> {
  const url = `${MANGADEX_ENDPOINT}/manga/${encodeURIComponent(id)}?includes[]=author&includes[]=artist`
  const body = await fetchJson<{ data?: MangaDexMangaPayload }>(url, {
    method: 'GET',
    headers: { Accept: 'application/json' }
  })

  if (!body.data) {
    throw new Error('MangaDex returned no matching manga.')
  }
  return normalizeMangaDexManga(body.data)
}

export async function searchMangaDex(search: string): Promise<MainstreamSearchResult[]> {
  const url = `${MANGADEX_ENDPOINT}/manga?title=${encodeURIComponent(search)}&limit=8&includes[]=author&includes[]=artist`
  const body = await fetchJson<{
    data?: (MangaDexMangaPayload & { attributes?: { year?: number | null } | null })[]
  }>(url, {
    method: 'GET',
    headers: { Accept: 'application/json' }
  })

  return (body.data ?? []).map(item => {
    const normalized = normalizeMangaDexManga(item)
    return {
      provider: 'mangadex',
      id: item.id,
      title: normalized.title || item.id,
      subtitle: normalized.artists.join(', '),
      year: item.attributes?.year ?? null,
      status: normalized.status,
      url: normalized.url
    }
  })
}

export async function fetchMangaUpdatesById(id: string): Promise<NormalizedSeriesMetadata> {
  const url = `${MANGAUPDATES_ENDPOINT}/series/${encodeURIComponent(id)}`
  const body = await fetchJson<MangaUpdatesSeriesPayload>(url, {
    method: 'GET',
    headers: { Accept: 'application/json' }
  })

  if (!body || typeof body.title !== 'string') {
    throw new Error('MangaUpdates returned no matching series.')
  }
  return normalizeMangaUpdatesSeries(body)
}

export async function searchMangaUpdates(search: string): Promise<MainstreamSearchResult[]> {
  const url = `${MANGAUPDATES_ENDPOINT}/series/search`
  const body = await fetchJson<{
    results?: { record?: { series_id: number; title: string; url?: string; year?: string; description?: string } }[]
  }>(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
    body: JSON.stringify({ search, perpage: 8 })
  })

  return (body.results ?? [])
    .map(r => r.record)
    .filter((r): r is NonNullable<typeof r> => Boolean(r))
    .map(record => ({
      provider: 'mangaupdates',
      id: String(record.series_id),
      title: record.title,
      subtitle: stripHtml(record.description).slice(0, 80),
      year: record.year ? Number(record.year) || null : null,
      url: record.url || `https://www.mangaupdates.com/series/${record.series_id}`
    }))
}

export async function fetchMainstreamMetadataByUrl(rawUrl: string): Promise<NormalizedSeriesMetadata | null> {
  const detected = detectMainstreamUrl(rawUrl)
  if (!detected) return null

  switch (detected.provider) {
    case 'anilist':
      return fetchAniListById(Number(detected.id))
    case 'mangadex':
      return fetchMangaDexById(detected.id)
    case 'mangaupdates':
      return fetchMangaUpdatesById(detected.id)
  }
}

export async function fetchMainstreamMetadataById(
  provider: MainstreamProviderId,
  id: string
): Promise<NormalizedSeriesMetadata> {
  switch (provider) {
    case 'anilist':
      return fetchAniListById(Number(id))
    case 'mangadex':
      return fetchMangaDexById(id)
    case 'mangaupdates':
      return fetchMangaUpdatesById(id)
  }
}

export async function searchMainstreamMetadata(
  provider: MainstreamProviderId,
  query: string
): Promise<MainstreamSearchResult[]> {
  const trimmed = query.trim()
  if (!trimmed) return []

  switch (provider) {
    case 'anilist':
      return searchAniList(trimmed)
    case 'mangadex':
      return searchMangaDex(trimmed)
    case 'mangaupdates':
      return searchMangaUpdates(trimmed)
  }
}
