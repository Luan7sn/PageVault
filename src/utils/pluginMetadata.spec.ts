import { describe, expect, it } from 'vitest'
import {
  cleanDecoratedTitle,
  mapPluginResponse,
  matchPluginUrl,
  type LoadedPlugin
} from './pluginMetadata'

const samplePlugin: LoadedPlugin = {
  pluginDir: 'C:/AppData/PageVault/plugins/community-metadata',
  tagRules: null,
  manifest: {
    id: 'community-metadata',
    name: 'Community Metadata',
    version: '1.0.0',
    description: 'Test',
    category: 'community',
    providers: [
      {
        id: 'catalog-a',
        name: 'Catalog A',
        hosts: ['catalog-a.example', 'alt.catalog-a.example'],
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
            genre: 'tags'
          }
        }
      },
      {
        id: 'catalog-b',
        name: 'Catalog B',
        hosts: ['catalog-b.example'],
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
    const match = matchPluginUrl('https://catalog-a.example/g/1051570/958ac96a85/', [samplePlugin])
    expect(match?.plugin.manifest.id).toBe('community-metadata')
    expect(match?.provider.id).toBe('catalog-a')
    expect(match?.captures).toEqual(['1051570', '958ac96a85'])

    expect(matchPluginUrl('https://catalog-a.example/g/1051570/958ac96a85/', [])).toBeNull()
  })

  it('cleans decorated titles and decodes entities', () => {
    expect(cleanDecoratedTitle('(C99) [Circle] JP Title | English Title &amp; More [English]')).toBe(
      'English Title & More'
    )
  })

  it('maps colon-namespace and numeric-namespace-objects payloads', () => {
    const catA = mapPluginResponse(
      {
        title: '[Circle] Sample Title [English]',
        category: 'English',
        tags: ['artist:Aoi Sato', 'group:Northwind Studio', 'genre:adventure']
      },
      samplePlugin.manifest.providers[0]
    )
    expect(catA.title).toBe('Sample Title')
    expect(catA.artists).toEqual(['Aoi Sato'])
    expect(catA.groups).toEqual(['Northwind Studio'])
    expect(catA.tags).toEqual(['adventure'])
    expect(catA.languages).toEqual(['english'])

    const catB = mapPluginResponse(
      {
        title: '[Artist] Sample Two',
        tags: [
          { name: 'Aoi Sato', namespace: 1 },
          { name: 'adventure', namespace: 9 },
          { name: 'english', namespace: 11 },
          { name: 'translated', namespace: 11 }
        ]
      },
      samplePlugin.manifest.providers[1]
    )
    expect(catB.artists).toEqual(['Aoi Sato'])
    expect(catB.tags).toEqual(['adventure'])
    expect(catB.languages).toEqual(['english'])
  })
})
