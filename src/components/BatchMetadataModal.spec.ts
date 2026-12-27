import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import type { SeriesInfo } from '../types/series'
import BatchMetadataModal from './BatchMetadataModal.vue'

const invoke = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args)
}))

const sampleSeries: SeriesInfo[] = [
  {
    name: 'Series One',
    path: 'C:/PageVault/Library/Series One',
    chapters: [{ name: 'Chapter 1', path: 'C:/PageVault/Library/Series One/Chapter 1', pageCount: 10 }],
    coverPath: null,
    totalPages: 10,
    hasExistingXml: true,
    existingXmlPath: 'C:/PageVault/Library/Series One/ComicInfo.xml'
  },
  {
    name: 'Series Two',
    path: 'C:/PageVault/Library/Series Two',
    chapters: [{ name: 'Chapter 1', path: 'C:/PageVault/Library/Series Two/Chapter 1', pageCount: 12 }],
    coverPath: null,
    totalPages: 12,
    hasExistingXml: false,
    existingXmlPath: null
  }
]

describe('BatchMetadataModal', () => {
  beforeEach(() => {
    useI18n().setLocale('en')
    invoke.mockReset().mockImplementation((cmd: string) => {
      if (cmd === 'read_comic_info') {
        return Promise.resolve(
          '<?xml version="1.0"?><ComicInfo xmlns:xs="http://www.w3.org/2001/XMLSchema"><Series>Series One</Series><Genre>Tags: Action, Languages: japanese, Pages: 10</Genre><xs:PublishingStatusTachiyomi>Ongoing</xs:PublishingStatusTachiyomi></ComicInfo>'
        )
      }
      if (cmd === 'write_series_metadata') {
        return Promise.resolve({ wroteSeriesXml: true, updatedCbzCount: 1, failedCbz: [] })
      }
      return Promise.resolve(null)
    })
  })

  it('applies status and appended tags across selected series via write_series_metadata', async () => {
    const wrapper = mount(BatchMetadataModal, {
      props: {
        selectedSeries: sampleSeries,
        metadataTarget: 'hybrid'
      },
      global: { stubs: { Teleport: true } }
    })

    await wrapper.get('#batch-status-select').setValue('Completed')
    await wrapper.get('#batch-tags-mode').setValue('append')
    await wrapper.get('#batch-tags-input').setValue('Drama')

    const applyBtn = wrapper.findAll('button').find(b => b.text().includes('Apply to 2 Series'))
    await applyBtn?.trigger('click')
    await flushPromises()

    expect(invoke).toHaveBeenCalledWith(
      'write_series_metadata',
      expect.objectContaining({
        seriesPath: 'C:/PageVault/Library/Series One',
        target: 'hybrid',
        content: expect.stringContaining('Tags: Action, Tags: Drama')
      })
    )
    expect(invoke).toHaveBeenCalledWith(
      'write_series_metadata',
      expect.objectContaining({
        seriesPath: 'C:/PageVault/Library/Series Two',
        target: 'hybrid',
        content: expect.stringContaining('<xs:PublishingStatusTachiyomi>Completed</xs:PublishingStatusTachiyomi>')
      })
    )
    expect(wrapper.text()).toContain('Updated 2 series (2 .cbz archive(s) updated).')
    expect(wrapper.emitted('applied')).toHaveLength(1)
  })
})
