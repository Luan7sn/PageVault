import { describe, expect, it } from 'vitest'
import {
  cleanNiyaniyaTitle,
  groupNiyaniyaTags,
  isNiyaniyaUrl,
  parseNiyaniyaUrl
} from './niyaniya'

describe('isNiyaniyaUrl', () => {
  it('accepts the hosts of the network', () => {
    expect(isNiyaniyaUrl('https://niyaniya.moe/g/25663/5fa87f153e1d')).toBe(true)
    expect(isNiyaniyaUrl('https://www.niyaniya.moe/g/25663/5fa87f153e1d')).toBe(true)
    expect(isNiyaniyaUrl('https://schale.network/g/25663/5fa87f153e1d')).toBe(true)
  })

  it('rejects the other sources and bare paths', () => {
    expect(isNiyaniyaUrl('https://e-hentai.org/g/1051570/958ac96a85/')).toBe(false)
    expect(isNiyaniyaUrl('g/25663/5fa87f153e1d')).toBe(false)
    expect(isNiyaniyaUrl('')).toBe(false)
  })
})

describe('parseNiyaniyaUrl', () => {
  it('reads the id and the key from a gallery url', () => {
    expect(parseNiyaniyaUrl('https://niyaniya.moe/g/25663/5fa87f153e1d')).toEqual({
      id: 25663,
      key: '5fa87f153e1d'
    })
  })

  it('accepts trailing slashes, query strings, hashes and mpv links', () => {
    expect(parseNiyaniyaUrl('https://niyaniya.moe/g/25663/5fa87f153e1d/')).toEqual({
      id: 25663,
      key: '5fa87f153e1d'
    })
    expect(parseNiyaniyaUrl('https://niyaniya.moe/g/25663/5fa87f153e1d/?page=3#top')).toEqual({
      id: 25663,
      key: '5fa87f153e1d'
    })
    expect(parseNiyaniyaUrl('https://niyaniya.moe/mpv/25663/5fa87f153e1d/')).toEqual({
      id: 25663,
      key: '5fa87f153e1d'
    })
  })

  it('lowercases the key', () => {
    expect(parseNiyaniyaUrl('https://niyaniya.moe/g/25663/5FA87F153E1D')?.key).toBe('5fa87f153e1d')
  })

  it('reads the id and the key from the path segments when the route is missing', () => {
    expect(parseNiyaniyaUrl('https://niyaniya.moe/25663/5fa87f153e1d')).toEqual({
      id: 25663,
      key: '5fa87f153e1d'
    })
  })

  it('rejects urls from other sources and malformed ones', () => {
    expect(parseNiyaniyaUrl('https://e-hentai.org/g/1051570/958ac96a85/')).toBeNull()
    expect(parseNiyaniyaUrl('https://niyaniya.moe/browse')).toBeNull()
    expect(parseNiyaniyaUrl('https://niyaniya.moe/g/25663/not-a-key')).toBeNull()
    expect(parseNiyaniyaUrl('')).toBeNull()
  })
})

describe('groupNiyaniyaTags', () => {
  it('splits the api namespaces into the ComicInfo fields', () => {
    const grouped = groupNiyaniyaTags([
      { name: 'azuma ryo', namespace: 1 },
      { name: 'service heaven', namespace: 2 },
      { name: 'pokemon', namespace: 3 },
      { name: 'lana', namespace: 5 },
      { name: 'sole female', namespace: 0 },
      { name: 'busty', namespace: 9 },
      { name: 'group', namespace: 10 },
      { name: 'nakadashi', namespace: 12 },
      { name: 'english', namespace: 11 }
    ])

    expect(grouped.artists).toEqual(['azuma ryo'])
    expect(grouped.groups).toEqual(['service heaven'])
    expect(grouped.parodies).toEqual(['pokemon'])
    expect(grouped.characters).toEqual(['lana'])
    expect(grouped.tags).toEqual(['sole female', 'busty', 'group', 'nakadashi'])
    expect(grouped.languages).toEqual(['english'])
  })

  it('treats a tag without a namespace as a general tag', () => {
    const grouped = groupNiyaniyaTags([{ name: 'ahegao', count: 1400 }])

    expect(grouped.tags).toEqual(['ahegao'])
  })

  it('drops the namespaces the reader does not display', () => {
    const grouped = groupNiyaniyaTags([
      { name: 'comic x', namespace: 4 },
      { name: 'cosplayer name', namespace: 6 },
      { name: 'uploader name', namespace: 7 },
      { name: 'ugly bastard', namespace: 8 },
      { name: 'reclassified', namespace: 13 }
    ])

    expect(grouped.artists).toEqual([])
    expect(grouped.groups).toEqual([])
    expect(grouped.parodies).toEqual([])
    expect(grouped.characters).toEqual([])
    expect(grouped.tags).toEqual([])
  })

  it('keeps only english among the language tags', () => {
    const grouped = groupNiyaniyaTags([
      { name: 'japanese', namespace: 11 },
      { name: 'chinese', namespace: 11 },
      { name: 'rewrite', namespace: 11 },
      { name: 'translated', namespace: 11 },
      { name: 'english', namespace: 11 }
    ])

    expect(grouped.languages).toEqual(['english'])
  })

  it('ignores empty entries and duplicates', () => {
    const grouped = groupNiyaniyaTags([
      { name: 'busty', namespace: 9 },
      { name: 'busty', namespace: 9 },
      { name: '   ', namespace: 9 },
      { name: 'english', namespace: 11 },
      { name: 'english', namespace: 11 }
    ])

    expect(grouped.tags).toEqual(['busty'])
    expect(grouped.languages).toEqual(['english'])
  })

  it('decodes the html entities carried by the api values', () => {
    const grouped = groupNiyaniyaTags([
      { name: 'chi&#039;aki', namespace: 5 },
      { name: 'kid&#039;s story', namespace: 3 },
      { name: 'tom &amp; jerry', namespace: 2 }
    ])

    expect(grouped.characters).toEqual(["chi'aki"])
    expect(grouped.parodies).toEqual(["kid's story"])
    expect(grouped.groups).toEqual(['tom & jerry'])
  })

  it('handles an empty list', () => {
    expect(groupNiyaniyaTags([]).tags).toEqual([])
  })
})

describe('cleanNiyaniyaTitle', () => {
  it('drops the leading [Artist] decoration of the nhentai title', () => {
    expect(cleanNiyaniyaTitle('[Azuma Ryo] Introverts Want to Have Hentai Sex Too!'))
      .toBe('Introverts Want to Have Hentai Sex Too!')
  })

  it('trims a title without decorations', () => {
    expect(cleanNiyaniyaTitle('  Introverts Want to Have Hentai Sex Too!  '))
      .toBe('Introverts Want to Have Hentai Sex Too!')
  })
})
