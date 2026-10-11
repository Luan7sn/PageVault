export interface EhentaiTarget {
  gid: number
  token: string
}

export interface EhentaiTagGroups {
  artists: string[]
  groups: string[]
  parodies: string[]
  characters: string[]
  tags: string[]
}

const E_HENTAI_URL_PATTERN = /(?:g|mpv)\/(\d+)\/([0-9a-f]+)/i

const NAMED_ENTITIES: Record<string, string> = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  nbsp: ' '
}

const HTML_ENTITY_PATTERN = /&(?:#(\d+)|#x([0-9a-f]+)|([a-z]+));/gi

function fromCodePoint(value: number): string {
  if (!Number.isInteger(value) || value < 0 || value > 0x10ffff) return ''
  return String.fromCodePoint(value)
}

/**
 * The E-Hentai API ships the titles with HTML entities (`&#039;` for `'`,
 * `&amp;` for `&`), so they are decoded before the values reach the form and the
 * ComicInfo file; `escapeXml` then only escapes the real characters. Entities
 * that are not recognized are kept untouched.
 */
export function decodeHtmlEntities(value: string): string {
  if (!value || !value.includes('&')) return value

  return value.replace(
    HTML_ENTITY_PATTERN,
    (match, decimal: string, hex: string, named: string) => {
      if (decimal) return fromCodePoint(Number(decimal))
      if (hex) return fromCodePoint(parseInt(hex, 16))

      return NAMED_ENTITIES[named.toLowerCase()] ?? match
    }
  )
}

/**
 * Extracts the gallery id and the token from an E-Hentai/ExHentai url.
 * Handles trailing slashes, query strings and hashes.
 */
export function parseEhentaiUrl(url: string): EhentaiTarget | null {
  const trimmed = url.trim()
  if (!trimmed) return null

  const directMatch = trimmed.match(E_HENTAI_URL_PATTERN)
  if (directMatch) {
    return { gid: Number(directMatch[1]), token: directMatch[2].toLowerCase() }
  }

  // Fallback for urls that only carry the gid/token as path segments.
  const segments = trimmed.split('/').filter(segment => segment.length > 0)
  const gidIndex = segments.findIndex(segment => /^\d+$/.test(segment))

  if (gidIndex < 0) return null

  const gid = Number(segments[gidIndex])
  const token = (segments[gidIndex + 1] ?? '').split(/[?#]/)[0]

  if (!gid || !/^[0-9a-f]+$/i.test(token)) return null

  return { gid, token: token.toLowerCase() }
}

/**
 * Splits the `namespace:value` tags returned by the E-Hentai API into the fields
 * used by the ComicInfo file.
 */
export function groupTagsByKind(tags: readonly string[]): EhentaiTagGroups {
  const groups: EhentaiTagGroups = {
    artists: [],
    groups: [],
    parodies: [],
    characters: [],
    tags: []
  }

  const push = (list: string[], value: string) => {
    if (value && !list.includes(value)) list.push(value)
  }

  for (const item of tags) {
    const separatorIndex = item.indexOf(':')
    if (separatorIndex < 0) continue

    const kind = item.slice(0, separatorIndex).trim().toLowerCase()
    const value = decodeHtmlEntities(item.slice(separatorIndex + 1).trim())

    switch (kind) {
      case 'artist':
        push(groups.artists, value)
        break
      case 'group':
        push(groups.groups, value)
        break
      case 'parody':
        push(groups.parodies, value)
        break
      case 'character':
        push(groups.characters, value)
        break
      case 'female':
      case 'mixed':
      case 'other':
        push(groups.tags, value)
        break
      default:
        break
    }
  }

  return groups
}

const LANGUAGE_BY_CATEGORY: Record<string, string> = {
  english: 'english',
  japanese: 'japanese',
  chinese: 'chinese',
  'non-h': 'english',
  misc: 'english'
}

export function mapCategoryToLanguage(category: string): string {
  return LANGUAGE_BY_CATEGORY[category.trim().toLowerCase()] ?? 'english'
}

/**
 * The api titles look like
 * `(Convention) [Circle (Artist)] Japanese Title | English Title (Parody) [Language]`,
 * but any of those parts can be missing, so every step below is optional.
 * Uploads that decorate the title with `{}` groups (e.g. `{Translator}`) are
 * handled as well.
 */
const PREFIX_PATTERN = /^(?:\([^()]*\)|\[[^\[\]]*\])\s*/
const TRAILING_BRACKETS_PATTERN = /(?:\s*\[[^\[\]]*\])+\s*$/
const TRAILING_PARENTHESES_PATTERN = /(?:\s*\([^()]*\))+$/
const TRAILING_BRACES_PATTERN = /(?:\s*\{[^{}]*\})+\s*$/
const TITLE_SEPARATOR_PATTERN = /\s*\|\s*/

/** Drops the leading `(Convention)`/`[Circle (Artist)]` groups, in any order. */
function stripTitlePrefixes(title: string): string {
  let current = title.trim()
  let previous = ''

  while (current !== previous) {
    previous = current
    current = current.replace(PREFIX_PATTERN, '').trim()
  }

  return current
}

/**
 * Drops the trailing decoration groups, e.g. `(Parody Names) [Language] [Translator]`
 * or `{Translator}`, while the brackets, parentheses and braces that belong to the
 * title itself are kept.
 */
function stripTitleSuffixes(title: string): string {
  let current = title.trim()
  let previous = ''

  while (current !== previous) {
    previous = current
    current = current
      .replace(TRAILING_BRACKETS_PATTERN, '')
      .replace(TRAILING_PARENTHESES_PATTERN, '')
      .replace(TRAILING_BRACES_PATTERN, '')
      .trim()
  }

  return current
}

/**
 * Extracts the translated title from an E-Hentai title. The right side of
 * "Japanese Title | English Title" wins; when the gallery has a single title, or
 * the translated side is empty, that single title is returned instead. The HTML
 * entities carried by the API (`&#039;` for `'`) are decoded first.
 */
export function cleanEhentaiTitle(rawTitle: string): string {
  const raw = decodeHtmlEntities(rawTitle).trim()
  if (!raw) return ''

  const body = stripTitlePrefixes(raw)
  const parts = body.split(TITLE_SEPARATOR_PATTERN)

  // The translation comes second; the first part is the fallback for galleries
  // that only carry one title.
  const candidates = parts.length > 1 ? [parts[1], parts[0]] : [parts[0]]

  for (const candidate of candidates) {
    const cleaned = stripTitleSuffixes(candidate)
    if (cleaned) return cleaned
  }

  // Everything was decorative (e.g. only "(C99) [Circle]"), so keep the raw text
  // instead of emptying the field.
  return stripTitleSuffixes(body) || raw
}