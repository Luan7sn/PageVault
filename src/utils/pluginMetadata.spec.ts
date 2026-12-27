import { describe, expect, it } from 'vitest'
import {
  cleanDecoratedTitle,
  mapPluginResponse,
  matchPluginUrl,
  type LoadedPlugin
} from './pluginMetadata'

const samplePlugin: LoadedPlugin = {
  pluginDir: 'C:/AppData/PageVault/plugins/nsfw-metadata',
  tagRules: null,
  manifest: {
    id: 'nsfw-metadata',
    name: 'NSFW Metadata',
    version: '1.0.0',
    description: 'Test',
    category: 'nsfw',
    providers: [
      {
        id: 'ehentai',
        name: 'E-Hentai',
        hosts: ['e-hentai.org', 'exhentai.org'],
        urlPattern: '(?:g|mpv)/(\\d+)/([0-9a-f]+)',
        mapping: {
          title: 'title',
          fallbackTitle: 'title_jpn',
          cleanDecoratedTitle: true,
          errorField: 'error',
          categoryLanguageField: 'category',
          categoryLanguageMap: { english: 'english', japanese: 'japanese' },
          tagsFormat: 'colon-namespace',
          tagsField: 'tags',
          namespaceMap: {
            artist: 'artists',
            group: 'groups',
            parody: 'parodies',
            character: 'characters',
            female: 'tags'
          }
        }
      },
      {
        id: 'niyaniya',
        name: 'niyaniya',
        hosts: ['niyaniya.moe'],
        urlPattern: '(?:g|mpv)/(\\d+)/([0-9a-f]+)',
        mapping: {
          title: 'title',
          cleanDecoratedTitle: true,
          tagsFormat: 'numeric-namespace-objects',
          tagsField: 'tags',
          namespaceMap: {
            '1': 'artists',
            '9': 'tags',
            '11': 'languages'
          },
          allowedLanguages: ['english']
        }
      }
    ]
  }
}

describe('pluginMetadata', () => {
  it('matches enabled plugin URLs and extracts captures', () => {
    const match = matchPluginUrl('https://exhentai.org/g/1051570/958ac96a85/', [samplePlugin])
    expect(match?.plugin.manifest.id).toBe('nsfw-metadata')
    expect(match?.provider.id).toBe('ehentai')
    expect(match?.captures).toEqual(['1051570', '958ac96a85'])

    expect(matchPluginUrl('https://exhentai.org/g/1051570/958ac96a85/', [])).toBeNull()
  })

  it('cleans decorated titles and decodes entities', () => {
    expect(cleanDecoratedTitle('(C99) [Circle] JP Title | English Title &amp; More [English]')).toBe(
      'English Title & More'
    )
  })

  it('maps colon-namespace and numeric-namespace-objects payloads', () => {
    const eh = mapPluginResponse(
      {
        title: '[Circle] Sample Title [English]',
        category: 'English',
        tags: ['artist:hayashi', 'group:service heaven', 'female:ahegao']
      },
      samplePlugin.manifest.providers[0]
    )
    expect(eh.title).toBe('Sample Title')
    expect(eh.artists).toEqual(['hayashi'])
    expect(eh.groups).toEqual(['service heaven'])
    expect(eh.tags).toEqual(['ahegao'])
    expect(eh.languages).toEqual(['english'])

    const nn = mapPluginResponse(
      {
        title: '[Artist] Sample Two',
        tags: [
          { name: 'hayashi', namespace: 1 },
          { name: 'ahegao', namespace: 9 },
          { name: 'english', namespace: 11 },
          { name: 'translated', namespace: 11 }
        ]
      },
      samplePlugin.manifest.providers[1]
    )
    expect(nn.artists).toEqual(['hayashi'])
    expect(nn.tags).toEqual(['ahegao'])
    expect(nn.languages).toEqual(['english'])
  })
})
