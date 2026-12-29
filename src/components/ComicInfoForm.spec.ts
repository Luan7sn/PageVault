import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import type { SeriesInfo } from '../types/series'
import { useI18n } from '../composables/useI18n'
import { usePlugins } from '../composables/usePlugins'
import { useSettings } from '../composables/useSettings'
import ComicInfoForm from './ComicInfoForm.vue'
import fixtureXml from '../utils/__fixtures__/ComicInfo.xml?raw'

const invoke = vi.fn()
const fetchMainstreamMetadataByUrl = vi.fn()
const fetchMainstreamMetadataById = vi.fn()
const searchMainstreamMetadata = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args),
  isTauri: () => true
}))

vi.mock('../services/metadataProviders', () => ({
  fetchMainstreamMetadataByUrl: (...args: unknown[]) => fetchMainstreamMetadataByUrl(...args),
  fetchMainstreamMetadataById: (...args: unknown[]) => fetchMainstreamMetadataById(...args),
  searchMainstreamMetadata: (...args: unknown[]) => searchMainstreamMetadata(...args)
}))

vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }))

const baseSettings = {
  organizerPath: 'C:/PageVault/Inbox',
  libraryPath: 'C:/PageVault/Library',
  optimizedPath: 'C:/PageVault/Optimized',
  outputFormat: 'webp' as const,
  maxWidth: 1600,
  webpQuality: 75,
  webpMethod: 6,
  avifQuality: 68,
  avifSpeed: 4,
  jxlQuality: 78,
  jxlEffort: 7,
  jxlLosslessJpeg: true,
  grayscale: false,
  compactCbz: true,
  customPresets: [],
  language: 'en' as const,
  theme: 'dark' as const,
  metadataTarget: 'mihon' as const,
  enabledModules: [] as string[],
  hideSupportLinks: false
}

const series: SeriesInfo = {
  name: 'Starlight Chronicles',
  path: 'C:/PageVault/Library/Starlight Chronicles',
  chapters: [
    {
      name: 'Chapter 1',
      path: 'C:/PageVault/Library/Starlight Chronicles/Chapter 1',
      pageCount: 2
    }
  ],
  coverPath: 'C:/PageVault/Library/Starlight Chronicles/cover.webp',
  totalPages: 24,
  hasExistingXml: true,
  existingXmlPath: 'C:/PageVault/Library/Starlight Chronicles/ComicInfo.xml'
}

describe('ComicInfoForm', () => {
  beforeEach(() => {
    localStorage.clear()
    useI18n().setLocale('en')
    useSettings().settings.value = { ...baseSettings }
    usePlugins().plugins.value = []

    invoke.mockReset().mockImplementation((command: string) => {
      if (command === 'get_settings') return Promise.resolve({ ...baseSettings })
      if (command === 'read_comic_info') return Promise.resolve(fixtureXml)
      if (command === 'write_comic_info') return Promise.resolve()
      if (command === 'write_series_metadata') {
        return Promise.resolve({ wroteSeriesXml: true, seriesXmlPath: series.existingXmlPath, updatedCbzCount: 0, failedCbz: [] })
      }
      return Promise.reject(new Error(`unexpected command: ${command}`))
    })
    fetchMainstreamMetadataByUrl.mockReset().mockResolvedValue(null)
    fetchMainstreamMetadataById.mockReset()
    searchMainstreamMetadata.mockReset()
  })

  it('fills the fields from the ComicInfo.xml of the entry being edited', async () => {
    const wrapper = mount(ComicInfoForm, { props: { series }, global: { stubs: { Teleport: true } } })
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('read_comic_info', { path: series.existingXmlPath })
    expect(wrapper.get<HTMLInputElement>('#title').element.value).toBe('Starlight Chronicles')
    expect(wrapper.get<HTMLInputElement>('#artists').element.value).toBe('Aoi Sato')
    expect(wrapper.get<HTMLInputElement>('#groups').element.value).toBe('Northwind Studio')
    expect(wrapper.get<HTMLInputElement>('#url-input').element.value).toBe('https://example.com/series/starlight-chronicles')
    expect(wrapper.get<HTMLSelectElement>('#status').element.value).toBe('Completed')
    expect(wrapper.get<HTMLInputElement>('#languages-input').element.value).toBe('english')
    expect(wrapper.get<HTMLTextAreaElement>('#tags-input').element.value).toContain('fantasy')
    expect(wrapper.get<HTMLInputElement>('#pages-input').element.value).toBe('24')
  })

  it('opens View Tags modal showing tags sorted alphabetically in a grid', async () => {
    const wrapper = mount(ComicInfoForm, { props: { series: null }, global: { stubs: { Teleport: true } } })

    await wrapper.get<HTMLTextAreaElement>('#tags-input').setValue('Romance, Action, Drama')
    const viewTagsBtn = wrapper.findAll('button').find(b => b.text() === 'View Tags')
    await viewTagsBtn?.trigger('click')
    await flushPromises()

    const grid = wrapper.get('[data-testid="view-tags-grid"]')
    const labels = grid.findAll('span.truncate').map(el => el.text())
    expect(labels).toEqual(['Action', 'Drama', 'Romance'])
  })

  it('searches and applies mainstream AniList metadata including Summary', async () => {
    searchMainstreamMetadata.mockResolvedValue([
      {
        provider: 'anilist',
        id: '30002',
        title: 'Berserk',
        subtitle: 'Berserk',
        year: 1989,
        url: 'https://anilist.co/manga/30002'
      }
    ])
    fetchMainstreamMetadataById.mockResolvedValue({
      provider: 'anilist',
      title: 'Berserk',
      summary: 'Dark fantasy epic.',
      artists: ['Kentaro Miura'],
      groups: [],
      parodies: [],
      characters: [],
      tags: ['Action', 'Dark Fantasy'],
      languages: ['japanese'],
      status: 'Ongoing',
      url: 'https://anilist.co/manga/30002'
    })

    const wrapper = mount(ComicInfoForm, { props: { series: null }, global: { stubs: { Teleport: true } } })
    await wrapper.get('#metadata-search-input').setValue('Berserk')
    const searchBtn = wrapper.findAll('button').find(b => b.text() === 'Search')
    await searchBtn?.trigger('click')
    await flushPromises()

    const applyItem = wrapper.findAll('button').find(b => b.text().includes('Berserk'))
    await applyItem?.trigger('click')
    await flushPromises()

    expect(wrapper.get<HTMLInputElement>('#title').element.value).toBe('Berserk')
    expect(wrapper.get<HTMLTextAreaElement>('#summary-input').element.value).toBe('Dark fantasy epic.')
    expect(wrapper.get<HTMLTextAreaElement>('#tags-input').element.value).toBe('Action, Dark Fantasy')
  })

  it('writes series metadata via write_series_metadata when submitting an entry', async () => {
    const wrapper = mount(ComicInfoForm, { props: { series }, global: { stubs: { Teleport: true } } })
    await flushPromises()

    await wrapper.get('form').trigger('submit')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith('write_series_metadata', {
      seriesPath: series.path,
      content: expect.stringContaining('<Series>Starlight Chronicles</Series>'),
      target: 'mihon'
    })
  })
})
