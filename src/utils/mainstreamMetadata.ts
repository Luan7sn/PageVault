import type { TachiyomiStatus } from '../types/tachiyomi'

export type MainstreamProviderId = 'anilist' | 'mangadex' | 'mangaupdates'

export interface NormalizedSeriesMetadata {
  provider: MainstreamProviderId | string
  title: string
  summary: string
  artists: string[]
  groups: string[]
  parodies: string[]
  characters: string[]
  tags: string[]
  languages: string[]
  status: TachiyomiStatus
  url: string
}

export interface MainstreamSearchResult {
  provider: MainstreamProviderId
  id: string
  title: string
  subtitle: string
  year?: number | null
  status?: string
  url: string
}

const NAMED_ENTITIES: Record<string, string> = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  nbsp: ' '
}

export function decodeHtmlEntities(value: string): string {
  if (!value || !value.includes('&')) return value

  return value.replace(
    /&(?:#(\d+)|#x([0-9a-f]+)|([a-z]+));/gi,
    (match, decimal: string, hex: string, named: string) => {
      if (decimal) {
        const cp = Number(decimal)
        return Number.isInteger(cp) && cp >= 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : ''
      }
      if (hex) {
        const cp = parseInt(hex, 16)
        return Number.isInteger(cp) && cp >= 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : ''
      }
      return NAMED_ENTITIES[named.toLowerCase()] ?? match
    }
  )
}

export function stripHtml(raw: string | null | undefined): string {
  if (!raw) return ''
  return decodeHtmlEntities(
    raw
      .replace(/<br\s*\/?>/gi, '\n')
      .replace(/<\/p>/gi, '\n\n')
      .replace(/<[^>]+>/g, '')
  )
    .replace(/\n{3,}/g, '\n\n')
    .trim()
}

function uniqueSorted(values: readonly string[]): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const raw of values) {
    const trimmed = raw.trim()
    if (!trimmed) continue
    const key = trimmed.toLowerCase()
    if (!seen.has(key)) {
      seen.add(key)
      out.push(trimmed)
    }
  }
  return out.sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' }))
}

function hostnameOf(rawUrl: string): string {
  try {
    return new URL(rawUrl).hostname.toLowerCase()
  } catch {
    return ''
  }
}

export function parseAniListUrl(rawUrl: string): number | null {
  const host = hostnameOf(rawUrl)
  if (host !== 'anilist.co' && !host.endsWith('.anilist.co')) return null
  const match = rawUrl.match(/\/manga\/(\d+)/i)
  return match ? Number(match[1]) : null
}

export function parseMangaDexUrl(rawUrl: string): string | null {
  const host = hostnameOf(rawUrl)
  if (host !== 'mangadex.org' && !host.endsWith('.mangadex.org')) return null
  const match = rawUrl.match(/\/title\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})/i)
  return match ? match[1].toLowerCase() : null
}

export function parseMangaUpdatesUrl(rawUrl: string): string | null {
  const host = hostnameOf(rawUrl)
  if (host !== 'mangaupdates.com' && !host.endsWith('.mangaupdates.com')) return null
  const modernMatch = rawUrl.match(/\/series\/([0-9a-zA-Z]+)/i)
  if (modernMatch && modernMatch[1].toLowerCase() !== 'id') {
    const slug = modernMatch[1]
    if (/^\d+$/.test(slug)) return slug
    const decoded = parseInt(slug, 36)
    return Number.isSafeInteger(decoded) && decoded > 0 ? String(decoded) : null
  }
  const legacyMatch = rawUrl.match(/[?&]id=(\d+)/i)
  return legacyMatch ? legacyMatch[1] : null
}

export function detectMainstreamUrl(
  rawUrl: string
): { provider: MainstreamProviderId; id: string } | null {
  const anilistId = parseAniListUrl(rawUrl)
  if (anilistId !== null) return { provider: 'anilist', id: String(anilistId) }

  const mangadexId = parseMangaDexUrl(rawUrl)
  if (mangadexId !== null) return { provider: 'mangadex', id: mangadexId }

  const muId = parseMangaUpdatesUrl(rawUrl)
  if (muId !== null) return { provider: 'mangaupdates', id: muId }

  return null
}

export function mapAniListStatus(status: string | null | undefined): TachiyomiStatus {
  switch ((status ?? '').toUpperCase()) {
    case 'RELEASING':
      return 'Ongoing'
    case 'FINISHED':
      return 'Completed'
    case 'CANCELLED':
      return 'Cancelled'
    case 'HIATUS':
      return 'On hiatus'
    default:
      return 'Unknown'
  }
}

export function mapMangaDexStatus(status: string | null | undefined): TachiyomiStatus {
  switch ((status ?? '').toLowerCase()) {
    case 'ongoing':
      return 'Ongoing'
    case 'completed':
      return 'Completed'
    case 'hiatus':
      return 'On hiatus'
    case 'cancelled':
      return 'Cancelled'
    default:
      return 'Unknown'
  }
}

function mapCountryToLanguage(country: string | null | undefined): string {
  switch ((country ?? '').toUpperCase()) {
    case 'JP':
    case 'JA':
      return 'japanese'
    case 'KR':
    case 'KO':
      return 'korean'
    case 'CN':
    case 'TW':
    case 'ZH':
      return 'chinese'
    case 'EN':
      return 'english'
    default:
      return 'english'
  }
}

export interface AniListMediaPayload {
  id: number
  siteUrl?: string | null
  title?: { english?: string | null; romaji?: string | null; native?: string | null } | null
  description?: string | null
  status?: string | null
  countryOfOrigin?: string | null
  genres?: (string | null)[] | null
  tags?: ({ name?: string | null; isMediaSpoiler?: boolean | null } | null)[] | null
  staff?: {
    edges?: ({
      role?: string | null
      node?: { name?: { full?: string | null } | null } | null
    } | null)[] | null
  } | null
}

export function normalizeAniListMedia(media: AniListMediaPayload): NormalizedSeriesMetadata {
  const title =
    media.title?.english?.trim() ||
    media.title?.romaji?.trim() ||
    media.title?.native?.trim() ||
    ''

  const artists: string[] = []
  for (const edge of media.staff?.edges ?? []) {
    const name = edge?.node?.name?.full?.trim()
    if (!name) continue
    const role = (edge?.role ?? '').toLowerCase()
    if (!role || role.includes('story') || role.includes('art')) {
      artists.push(name)
    }
  }

  const rawTags: string[] = []
  for (const genre of media.genres ?? []) {
    if (genre) rawTags.push(genre)
  }
  for (const tag of media.tags ?? []) {
    if (tag?.name && !tag.isMediaSpoiler) rawTags.push(tag.name)
  }

  return {
    provider: 'anilist',
    title,
    summary: stripHtml(media.description),
    artists: uniqueSorted(artists),
    groups: [],
    parodies: [],
    characters: [],
    tags: uniqueSorted(rawTags),
    languages: [mapCountryToLanguage(media.countryOfOrigin)],
    status: mapAniListStatus(media.status),
    url: media.siteUrl?.trim() || `https://anilist.co/manga/${media.id}`
  }
}

export interface MangaDexRelationship {
  type: string
  attributes?: { name?: string | null } | null
}

export interface MangaDexMangaPayload {
  id: string
  attributes?: {
    title?: Record<string, string> | null
    altTitles?: Record<string, string>[] | null
    description?: Record<string, string> | null
    status?: string | null
    originalLanguage?: string | null
    tags?: ({ attributes?: { name?: Record<string, string> | null } | null } | null)[] | null
  } | null
  relationships?: MangaDexRelationship[] | null
}

function pickLocalizedText(map: Record<string, string> | null | undefined): string {
  if (!map) return ''
  return (
    map.en?.trim() ||
    map['ja-ro']?.trim() ||
    map.ja?.trim() ||
    Object.values(map).find(v => typeof v === 'string' && v.trim().length > 0)?.trim() ||
    ''
  )
}

export function normalizeMangaDexManga(manga: MangaDexMangaPayload): NormalizedSeriesMetadata {
  const attrs = manga.attributes
  const title =
    pickLocalizedText(attrs?.title) ||
    (attrs?.altTitles ?? []).map(pickLocalizedText).find(Boolean) ||
    ''

  const artists: string[] = []
  for (const rel of manga.relationships ?? []) {
    if ((rel.type === 'author' || rel.type === 'artist') && rel.attributes?.name) {
      artists.push(rel.attributes.name)
    }
  }

  const rawTags: string[] = []
  for (const tag of attrs?.tags ?? []) {
    const tagName = pickLocalizedText(tag?.attributes?.name)
    if (tagName) rawTags.push(tagName)
  }

  return {
    provider: 'mangadex',
    title,
    summary: stripHtml(pickLocalizedText(attrs?.description)),
    artists: uniqueSorted(artists),
    groups: [],
    parodies: [],
    characters: [],
    tags: uniqueSorted(rawTags),
    languages: [mapCountryToLanguage(attrs?.originalLanguage)],
    status: mapMangaDexStatus(attrs?.status),
    url: `https://mangadex.org/title/${manga.id}`
  }
}

export interface MangaUpdatesSeriesPayload {
  series_id?: number
  title?: string | null
  url?: string | null
  description?: string | null
  completed?: boolean | null
  genres?: ({ genre?: string | null } | null)[] | null
  categories?: ({ category?: string | null } | null)[] | null
  authors?: ({ name?: string | null } | null)[] | null
}

export function normalizeMangaUpdatesSeries(
  series: MangaUpdatesSeriesPayload
): NormalizedSeriesMetadata {
  const rawTags: string[] = []
  for (const g of series.genres ?? []) {
    if (g?.genre) rawTags.push(g.genre)
  }
  for (const c of series.categories ?? []) {
    if (c?.category) rawTags.push(c.category)
  }

  const artists = (series.authors ?? [])
    .map(a => a?.name?.trim() ?? '')
    .filter(Boolean)

  return {
    provider: 'mangaupdates',
    title: decodeHtmlEntities(series.title?.trim() ?? ''),
    summary: stripHtml(series.description),
    artists: uniqueSorted(artists),
    groups: [],
    parodies: [],
    characters: [],
    tags: uniqueSorted(rawTags),
    languages: ['english'],
    status: series.completed === true ? 'Completed' : series.completed === false ? 'Ongoing' : 'Unknown',
    url: series.url?.trim() || (series.series_id ? `https://www.mangaupdates.com/series/${series.series_id}` : '')
  }
}
