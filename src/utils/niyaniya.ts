import { cleanEhentaiTitle, decodeHtmlEntities } from './ehentai'

export interface NiyaniyaTarget {
  id: number
  key: string
}

export interface NiyaniyaTag {
  name: string
  count?: number
  namespace?: number
}

export interface NiyaniyaGallery {
  id: number
  key: string
  created_at?: number
  title: string
  tags?: NiyaniyaTag[]
  statistic?: {
    views?: number
    downloads?: number
    favorites?: number
  }
}

/**
 * Tag namespaces used by the Schale Network API. The values were read from the
 * bundle served by niyaniya.moe (`/assets/main-*.js`): the detail endpoint ships
 * the numeric `namespace` of every tag, not the `artist:value` strings of the
 * E-Hentai API.
 */
export const NIYANIYA_NAMESPACES = {
  general: 0,
  artist: 1,
  circle: 2,
  parody: 3,
  magazine: 4,
  character: 5,
  cosplayer: 6,
  uploader: 7,
  male: 8,
  female: 9,
  mixed: 10,
  language: 11,
  other: 12,
  reclass: 13
} as const

export interface NiyaniyaTagGroups {
  artists: string[]
  groups: string[]
  parodies: string[]
  characters: string[]
  tags: string[]
  languages: string[]
}

const NIYANIYA_HOSTS = ['niyaniya.moe', 'schale.network']
const NIYANIYA_URL_PATTERN = /(?:g|mpv)\/(\d+)\/([0-9a-f]+)/i

function hostnameOf(url: string): string {
  try {
    return new URL(url).hostname.toLowerCase()
  } catch {
    return ''
  }
}

/**
 * True when the url points at the niyaniya.moe network, which is the switch the
 * form uses to choose the metadata source. A bare path without a host is not
 * enough: E-Hentai uses the same `gid/token` shape.
 */
export function isNiyaniyaUrl(url: string): boolean {
  const host = hostnameOf(url)
  return NIYANIYA_HOSTS.some(allowed => host === allowed || host.endsWith(`.${allowed}`))
}

/**
 * Extracts the gallery id and the key from a niyaniya.moe url
 * (`/g/25663/5fa87f153e1d`). Handles trailing slashes, query strings and hashes.
 */
export function parseNiyaniyaUrl(url: string): NiyaniyaTarget | null {
  if (!isNiyaniyaUrl(url)) return null

  const trimmed = url.trim()
  const directMatch = trimmed.match(NIYANIYA_URL_PATTERN)
  if (directMatch) {
    return { id: Number(directMatch[1]), key: directMatch[2].toLowerCase() }
  }

  // Fallback for urls that only carry the id/key as path segments.
  const segments = trimmed.split('/').filter(segment => segment.length > 0)
  const idIndex = segments.findIndex(segment => /^\d+$/.test(segment))

  if (idIndex < 0) return null

  const id = Number(segments[idIndex])
  const key = (segments[idIndex + 1] ?? '').split(/[?#]/)[0]

  if (!id || !/^[0-9a-f]+$/i.test(key)) return null

  return { id, key: key.toLowerCase() }
}

/**
 * Splits the tags returned by the niyaniya.moe API into the fields used by the
 * ComicInfo file. Only the namespaces the reader displays are mapped: artists,
 * circles, parodies, characters, and the general/female/mixed/other tags. The
 * remaining namespaces (magazine, cosplayer, uploader, male, reclass) are
 * dropped, and among the languages only `english` is kept — `translated` and
 * `rewrite` are statuses, not languages.
 */
export function groupNiyaniyaTags(tags: readonly NiyaniyaTag[]): NiyaniyaTagGroups {
  const groups: NiyaniyaTagGroups = {
    artists: [],
    groups: [],
    parodies: [],
    characters: [],
    tags: [],
    languages: []
  }

  const push = (list: string[], value: string) => {
    if (value && !list.includes(value)) list.push(value)
  }

  for (const item of tags) {
    const namespace = item.namespace ?? NIYANIYA_NAMESPACES.general
    const value = decodeHtmlEntities(item.name ?? '').trim()
    if (!value) continue

    switch (namespace) {
      case NIYANIYA_NAMESPACES.artist:
        push(groups.artists, value)
        break
      case NIYANIYA_NAMESPACES.circle:
        push(groups.groups, value)
        break
      case NIYANIYA_NAMESPACES.parody:
        push(groups.parodies, value)
        break
      case NIYANIYA_NAMESPACES.character:
        push(groups.characters, value)
        break
      case NIYANIYA_NAMESPACES.general:
      case NIYANIYA_NAMESPACES.female:
      case NIYANIYA_NAMESPACES.mixed:
      case NIYANIYA_NAMESPACES.other:
        push(groups.tags, value)
        break
      case NIYANIYA_NAMESPACES.language:
        if (value.toLowerCase() === 'english') push(groups.languages, 'english')
        break
      default:
        break
    }
  }

  return groups
}

/**
 * The niyaniya.moe titles use the nhentai format (`[Artist] Title`), which is a
 * subset of the decorations the shared E-Hentai cleaner already drops.
 */
export function cleanNiyaniyaTitle(rawTitle: string): string {
  return cleanEhentaiTitle(rawTitle)
}
