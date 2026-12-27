import { describe, expect, it } from 'vitest'
import {
  detectMainstreamUrl,
  normalizeAniListMedia,
  normalizeMangaDexManga,
  normalizeMangaUpdatesSeries,
  parseAniListUrl,
  parseMangaDexUrl,
  parseMangaUpdatesUrl,
  stripHtml
} from './mainstreamMetadata'

describe('mainstreamMetadata URL parsers', () => {
  it('parses AniList, MangaDex, and MangaUpdates URLs', () => {
    expect(parseAniListUrl('https://anilist.co/manga/30002/Berserk/')).toBe(30002)
    expect(parseAniListUrl('https://example.com/manga/30002')).toBeNull()

    expect(parseMangaDexUrl('https://mangadex.org/title/a96676e5-8ae2-425e-b549-7f15dd34a6d8/kaguya')).toBe(
      'a96676e5-8ae2-425e-b549-7f15dd34a6d8'
    )
    expect(parseMangaDexUrl('https://mangadex.org/chapter/123')).toBeNull()

    expect(parseMangaUpdatesUrl('https://www.mangaupdates.com/series/abc123xyz/berserk')).toBe(
      String(parseInt('abc123xyz', 36))
    )
    expect(parseMangaUpdatesUrl('https://www.mangaupdates.com/series/88/berserk')).toBe('88')
    expect(parseMangaUpdatesUrl('https://www.mangaupdates.com/series.html?id=88')).toBe('88')

    expect(detectMainstreamUrl('https://anilist.co/manga/30002')).toEqual({
      provider: 'anilist',
      id: '30002'
    })
    expect(detectMainstreamUrl('https://unknown.example.com/123')).toBeNull()
  })
})

describe('mainstreamMetadata normalizers', () => {
  it('strips HTML tags and entities cleanly', () => {
    expect(stripHtml('<p>Hello &amp; <i>world</i></p><br>Next')).toBe('Hello & world\n\nNext')
  })

  it('normalizes AniList GraphQL payload', () => {
    const normalized = normalizeAniListMedia({
      id: 30002,
      siteUrl: 'https://anilist.co/manga/30002',
      title: { english: 'Berserk', romaji: 'Berserk' },
      description: '<p>Dark fantasy &amp; action.</p>',
      status: 'RELEASING',
      countryOfOrigin: 'JP',
      genres: ['Action', 'Dark Fantasy'],
      tags: [
        { name: 'Swordplay', isMediaSpoiler: false },
        { name: 'Hidden Twist', isMediaSpoiler: true }
      ],
      staff: {
        edges: [
          { role: 'Story & Art', node: { name: { full: 'Kentaro Miura' } } },
          { role: 'Translator', node: { name: { full: 'Someone' } } }
        ]
      }
    })

    expect(normalized.title).toBe('Berserk')
    expect(normalized.summary).toBe('Dark fantasy & action.')
    expect(normalized.artists).toEqual(['Kentaro Miura'])
    expect(normalized.tags).toEqual(['Action', 'Dark Fantasy', 'Swordplay'])
    expect(normalized.languages).toEqual(['japanese'])
    expect(normalized.status).toBe('Ongoing')
  })

  it('normalizes MangaDex REST payload', () => {
    const normalized = normalizeMangaDexManga({
      id: 'a96676e5-8ae2-425e-b549-7f15dd34a6d8',
      attributes: {
        title: { en: 'Yotsuba&!' },
        description: { en: 'Slice of life comedy.' },
        status: 'ongoing',
        originalLanguage: 'ja',
        tags: [{ attributes: { name: { en: 'Comedy' } } }]
      },
      relationships: [{ type: 'author', attributes: { name: 'Kiyohiko Azuma' } }]
    })

    expect(normalized.title).toBe('Yotsuba&!')
    expect(normalized.artists).toEqual(['Kiyohiko Azuma'])
    expect(normalized.tags).toEqual(['Comedy'])
    expect(normalized.languages).toEqual(['japanese'])
    expect(normalized.status).toBe('Ongoing')
  })

  it('normalizes MangaUpdates REST payload', () => {
    const normalized = normalizeMangaUpdatesSeries({
      series_id: 88,
      title: 'Vinland Saga',
      description: 'Vikings &amp; redemption.',
      completed: false,
      genres: [{ genre: 'Historical' }],
      categories: [{ category: 'Vikings' }],
      authors: [{ name: 'Makoto Yukimura' }]
    })

    expect(normalized.title).toBe('Vinland Saga')
    expect(normalized.summary).toBe('Vikings & redemption.')
    expect(normalized.artists).toEqual(['Makoto Yukimura'])
    expect(normalized.tags).toEqual(['Historical', 'Vikings'])
    expect(normalized.status).toBe('Ongoing')
  })
})
