import type { TachiyomiEntry, TachiyomiStatus } from '../types/tachiyomi'

/**
 * Name of the metadata file expected by the Mihon local source.
 */
export const COMIC_INFO_FILE_NAME = 'ComicInfo.xml'

/**
 * Line separator used when writing the ComicInfo document.
 * The reference fixture (`src/utils/__fixtures__/ComicInfo.xml`) uses Windows line
 * endings, so the generated file stays byte-identical to it.
 */
export const LINE_SEPARATOR = '\r\n'

/**
 * Statuses accepted by the Mihon local source.
 */
export const TACHIYOMI_STATUSES: readonly TachiyomiStatus[] = [
  'Unknown',
  'Ongoing',
  'Completed',
  'Licensed',
  'Publishing finished',
  'Cancelled',
  'On hiatus'
]

export const DEFAULT_STATUS: TachiyomiStatus = 'Completed'

const GENRE_SEPARATOR = ', '
const LIST_SEPARATOR_PATTERN = /,\s*/

export interface ParsedComicInfo {
  title: string
  summary: string
  artists: string
  groups: string
  parodies: string
  characters: string
  tags: string
  languages: string
  pages: string
  url: string
  /**
   * Only values accepted by the Mihon local source are returned here; an unknown
   * status becomes an empty string so the caller keeps the default.
   */
  status: TachiyomiStatus | ''
}

/**
 * Escapes the characters that are not allowed as raw text inside an XML element.
 */
export function escapeXml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&apos;')
}

/**
 * Splits a comma separated user input into a sorted list of unique values.
 */
export function splitList(value: string): string[] {
  if (!value) return []

  const items = value
    .split(LIST_SEPARATOR_PATTERN)
    .map(item => item.trim())
    .filter(item => item.length > 0)

  return Array.from(new Set(items)).sort()
}

/**
 * Appends the values of `incoming` to a comma separated field, skipping the ones
 * it already carries. The result is sorted and unique, like `splitList`, so the
 * form shows exactly what `buildComicInfoXml` writes.
 */
export function mergeList(current: string, incoming: readonly string[]): string {
  const merged = splitList(current)

  for (const raw of incoming) {
    const value = raw.trim()
    if (value && !merged.includes(value)) merged.push(value)
  }

  return merged.sort().join(GENRE_SEPARATOR)
}

/**
 * Builds the list of entries written inside the `<Genre>` element.
 * The order is part of the format expected by the Mihon local source.
 */
export function buildGenreItems(entry: TachiyomiEntry): string[] {
  return [
    ...splitList(entry.parodies).map(value => `Parodies: ${value}`),
    ...splitList(entry.characters).map(value => `Characters: ${value}`),
    ...splitList(entry.tags).map(value => `Tags: ${value}`),
    ...splitList(entry.artists).map(value => `Artists: ${value}`),
    ...splitList(entry.groups).map(value => `Groups: ${value}`),
    ...splitList(entry.languages).map(value => `Languages: ${value}`),
    `Pages: ${entry.pages.trim()}`
  ]
}

/**
 * Serializes an entry into the ComicInfo document consumed by Mihon.
 * The tag names, their order and the indentation must not change: the format is
 * pinned by the reference fixture in `src/utils/__fixtures__`.
 */
export function buildComicInfoXml(entry: TachiyomiEntry): string {
  const genre = buildGenreItems(entry).join(GENRE_SEPARATOR)
  const summary = (entry.summary ?? '').trim()
  const summaryElement = summary ? `  <Summary>${escapeXml(summary)}</Summary>${LINE_SEPARATOR}` : ''
  const url = entry.url.trim()
  const webElement = url ? `  <Web>${escapeXml(url)}</Web>${LINE_SEPARATOR}` : ''

  const lines = [
    `<?xml version='1.0' encoding='UTF-8'?>`,
    `<ComicInfo xmlns:xs="http://www.w3.org/2001/XMLSchema">`,
    `  <Series>${escapeXml(entry.title.trim())}</Series>`,
    `${summaryElement}  <Writer>${escapeXml(splitList(entry.artists).join(GENRE_SEPARATOR))}</Writer>`,
    `  <Penciller>${escapeXml(splitList(entry.groups).join(GENRE_SEPARATOR))}</Penciller>`,
    `  <Genre>${escapeXml(genre)}</Genre>`,
    `${webElement}  <xs:PublishingStatusTachiyomi>${escapeXml(entry.status)}</xs:PublishingStatusTachiyomi>`,
    `</ComicInfo>`
  ]

  return lines.join(LINE_SEPARATOR)
}

/**
 * Returns the text content of the first element matching the given name,
 * ignoring any namespace prefix (e.g. `xs:PublishingStatusTachiyomi`).
 */
function getTagText(document: Document, name: string): string {
  const byName = document.getElementsByTagName(name)
  if (byName.length > 0) return byName[0].textContent ?? ''

  const byLocalName = document.getElementsByTagNameNS('*', name)
  if (byLocalName.length > 0) return byLocalName[0].textContent ?? ''

  return ''
}

export function isTachiyomiStatus(value: string): value is TachiyomiStatus {
  return (TACHIYOMI_STATUSES as readonly string[]).includes(value)
}

/**
 * Parses a `<Genre>` element back into the individual fields.
 * Unknown or malformed entries are ignored instead of aborting the whole parse.
 */
export function parseGenre(
  genre: string
): Pick<ParsedComicInfo, 'parodies' | 'characters' | 'tags' | 'languages' | 'pages'> {
  const parodies: string[] = []
  const characters: string[] = []
  const tags: string[] = []
  const languages: string[] = []
  const pages: string[] = []

  for (const item of genre.split(GENRE_SEPARATOR)) {
    const separatorIndex = item.indexOf(':')
    if (separatorIndex < 0) continue

    const kind = item.slice(0, separatorIndex).trim().toLowerCase()
    const value = item.slice(separatorIndex + 1).trim()
    if (!value) continue

    switch (kind) {
      case 'parodies':
        parodies.push(value)
        break
      case 'characters':
        characters.push(value)
        break
      case 'tags':
        tags.push(value)
        break
      case 'languages':
        languages.push(value)
        break
      case 'pages':
        pages.push(value)
        break
      default:
        break
    }
  }

  return {
    parodies: parodies.join(GENRE_SEPARATOR),
    characters: characters.join(GENRE_SEPARATOR),
    tags: tags.join(GENRE_SEPARATOR),
    languages: languages.join(GENRE_SEPARATOR),
    pages: pages.join(GENRE_SEPARATOR)
  }
}

/**
 * Reads an existing ComicInfo document. Returns `null` when the content is not
 * a valid XML document, so callers can fall back to the scanned data.
 */
export function parseComicInfoXml(content: string): ParsedComicInfo | null {
  const document = new DOMParser().parseFromString(content, 'text/xml')

  if (document.getElementsByTagName('parsererror').length > 0) return null

  const rawStatus = getTagText(document, 'PublishingStatusTachiyomi')

  return {
    title: getTagText(document, 'Series'),
    summary: getTagText(document, 'Summary'),
    artists: getTagText(document, 'Writer'),
    groups: getTagText(document, 'Penciller'),
    url: getTagText(document, 'Web'),
    status: isTachiyomiStatus(rawStatus) ? rawStatus : '',
    ...parseGenre(getTagText(document, 'Genre'))
  }
}

/**
 * Validates the fields needed to write a ComicInfo document.
 * Returns an error message or `null` when the entry is valid.
 */
export function validateComicInfoEntry(entry: TachiyomiEntry): string | null {
  if (!entry.title.trim()) return 'The title is required.'

  const pages = entry.pages.trim()
  if (pages && !/^\d+$/.test(pages)) return 'The pages field must contain only numbers.'

  return null
}