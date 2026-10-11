import { describe, expect, it } from 'vitest'
import {
  cleanEhentaiTitle,
  decodeHtmlEntities,
  groupTagsByKind,
  mapCategoryToLanguage,
  parseEhentaiUrl
} from './ehentai'

describe('parseEhentaiUrl', () => {
  it('reads the gid and the token from a gallery url', () => {
    expect(parseEhentaiUrl('https://e-hentai.org/g/1051570/958ac96a85/')).toEqual({
      gid: 1051570,
      token: '958ac96a85'
    })
  })

  it('accepts exhentai, mpv links, query strings and hashes', () => {
    expect(parseEhentaiUrl('https://exhentai.org/g/1051570/958ac96a85')).toEqual({
      gid: 1051570,
      token: '958ac96a85'
    })
    expect(parseEhentaiUrl('https://e-hentai.org/mpv/1051570/958ac96a85/')).toEqual({
      gid: 1051570,
      token: '958ac96a85'
    })
    expect(parseEhentaiUrl('https://e-hentai.org/g/1051570/958ac96a85/?p=1#comments')).toEqual({
      gid: 1051570,
      token: '958ac96a85'
    })
  })

  it('lowercases the token', () => {
    expect(parseEhentaiUrl('https://e-hentai.org/g/1051570/958AC96A85/')?.token).toBe('958ac96a85')
  })

  it('rejects invalid urls', () => {
    expect(parseEhentaiUrl('')).toBeNull()
    expect(parseEhentaiUrl('https://e-hentai.org/favorites.php')).toBeNull()
    expect(parseEhentaiUrl('https://e-hentai.org/g/not-a-number/958ac96a85/')).toBeNull()
  })
})

describe('decodeHtmlEntities', () => {
  it('decodes the entities sent by the api', () => {
    expect(decodeHtmlEntities('O&#039;Neil &amp; Co.')).toBe("O'Neil & Co.")
    expect(decodeHtmlEntities('&quot;Quoted&quot; &lt;title&gt;')).toBe('"Quoted" <title>')
    expect(decodeHtmlEntities('Tom &amp; Jerry&#39;s')).toBe("Tom & Jerry's")
  })

  it('decodes numeric and hexadecimal code points', () => {
    expect(decodeHtmlEntities('&#039;')).toBe("'")
    expect(decodeHtmlEntities('&#x27;')).toBe("'")
    expect(decodeHtmlEntities('&#x1F600;')).toBe('😀')
  })

  it('keeps the text and the unknown entities untouched', () => {
    expect(decodeHtmlEntities('Arora Girls Surprise')).toBe('Arora Girls Surprise')
    expect(decodeHtmlEntities('')).toBe('')
    expect(decodeHtmlEntities('&unknownentity; &#; &')).toBe('&unknownentity; &#; &')
  })
})

describe('groupTagsByKind', () => {
  it('splits the api tags into the ComicInfo fields', () => {
    const grouped = groupTagsByKind([
      'artist:hayashi',
      'group:service heaven',
      'parody:pokemon',
      'character:lana',
      'female:sole female',
      'mixed:group',
      'other:nakadashi',
      'male:sole male',
      'language:english',
      'reclass:something'
    ])

    expect(grouped.artists).toEqual(['hayashi'])
    expect(grouped.groups).toEqual(['service heaven'])
    expect(grouped.parodies).toEqual(['pokemon'])
    expect(grouped.characters).toEqual(['lana'])
    expect(grouped.tags).toEqual(['sole female', 'group', 'nakadashi'])
  })

  it('ignores malformed entries and duplicates', () => {
    const grouped = groupTagsByKind(['artist:hayashi', 'artist:hayashi', 'no-namespace'])

    expect(grouped.artists).toEqual(['hayashi'])
    expect(grouped.tags).toEqual([])
  })

  it('decodes the html entities carried by the api values', () => {
    const grouped = groupTagsByKind([
      "character:chi&#039;aki",
      "parody:kid&#039;s story",
      'group:tom &amp; jerry'
    ])

    expect(grouped.characters).toEqual(["chi'aki"])
    expect(grouped.parodies).toEqual(["kid's story"])
    expect(grouped.groups).toEqual(['tom & jerry'])
  })

  it('handles an empty list', () => {
    expect(groupTagsByKind([]).tags).toEqual([])
  })
})

describe('mapCategoryToLanguage', () => {
  it('maps the known categories', () => {
    expect(mapCategoryToLanguage('Japanese')).toBe('japanese')
    expect(mapCategoryToLanguage('Chinese')).toBe('chinese')
    expect(mapCategoryToLanguage('Non-H')).toBe('english')
    expect(mapCategoryToLanguage('Misc')).toBe('english')
  })

  it('falls back to english', () => {
    expect(mapCategoryToLanguage('Doujinshi')).toBe('english')
  })
})

describe('cleanEhentaiTitle', () => {
  it('keeps the translated title, without the prefixes and suffixes', () => {
    expect(cleanEhentaiTitle('[Service Heaven (Hayashi)] Arora Girls Surprise | Arora Girls Surprise (Pokemon) [English]'))
      .toBe('Arora Girls Surprise')
  })

  it('keeps brackets that are part of the title', () => {
    expect(cleanEhentaiTitle('[Circle] Title [Remastered] part 2'))
      .toBe('Title [Remastered] part 2')
  })

  it('trims a title without decorations', () => {
    expect(cleanEhentaiTitle('  Arora Girls Surprise  ')).toBe('Arora Girls Surprise')
  })

  it('drops a leading convention group', () => {
    expect(
      cleanEhentaiTitle(
        '(C99) [Service Heaven (Hayashi)] アローラガールズサプライズ | Arora Girls Surprise (Pokemon) [English] [Hayashi] [Upscaled]'
      )
    ).toBe('Arora Girls Surprise')
  })

  it('decodes the html entities of the api title', () => {
    expect(
      cleanEhentaiTitle("[Circle] Girl&#039;s Night | Girl&#039;s Night (Parody) [English] [Translator]")
    ).toBe("Girl's Night")

    expect(cleanEhentaiTitle('Tom &amp; Jerry&#039;s Day')).toBe("Tom & Jerry's Day")
  })

  it('drops a trailing translator written between curly braces', () => {
    expect(cleanEhentaiTitle('English Title (Parody) [English] {Translator}')).toBe('English Title')
    expect(cleanEhentaiTitle('English Title {Translator} {Upscaler}')).toBe('English Title')
    expect(cleanEhentaiTitle('English Title {Group (Artist)}')).toBe('English Title')
  })

  it('keeps curly braces that are part of the title', () => {
    expect(cleanEhentaiTitle('[Circle] Title {Remastered} part 2')).toBe('Title {Remastered} part 2')
  })

  it('keeps the only title that is present', () => {
    expect(cleanEhentaiTitle('(C99) [Circle (Artist)] 日本語タイトル')).toBe('日本語タイトル')
    expect(cleanEhentaiTitle('English Title (Parody) [English] [Translator]')).toBe('English Title')
    expect(cleanEhentaiTitle('Arora Girls Surprise | ')).toBe('Arora Girls Surprise')
  })

  it('falls back to the raw text when every part is decorative', () => {
    expect(cleanEhentaiTitle('(C99)')).toBe('(C99)')
    expect(cleanEhentaiTitle('   ')).toBe('')
  })
})