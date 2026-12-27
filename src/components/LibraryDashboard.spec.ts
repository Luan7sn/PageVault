import { beforeEach, describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import type { SeriesInfo } from '../types/series'
import LibraryDashboard from './LibraryDashboard.vue'

const sampleSeries: SeriesInfo[] = [
  {
    name: 'Series A',
    path: 'C:/Lib/Series A',
    chapters: [{ name: 'Ch 1', path: 'C:/Lib/Series A/Ch 1', pageCount: 10, sizeBytes: 1024 * 1024 }],
    coverPath: 'C:/Lib/Series A/cover.jpg',
    totalPages: 10,
    totalBytes: 1024 * 1024,
    hasExistingXml: true,
    existingXmlPath: 'C:/Lib/Series A/ComicInfo.xml'
  },
  {
    name: 'Series B',
    path: 'C:/Lib/Series B',
    chapters: [{ name: 'Ch 1', path: 'C:/Lib/Series B/Ch 1', pageCount: 20, sizeBytes: 2 * 1024 * 1024 }],
    coverPath: null,
    totalPages: 20,
    totalBytes: 2 * 1024 * 1024,
    hasExistingXml: false,
    existingXmlPath: null
  }
]

describe('LibraryDashboard', () => {
  beforeEach(() => {
    useI18n().setLocale('en')
  })

  it('renders KPIs, space saved, and emits filter & action events on click', async () => {
    const wrapper = mount(LibraryDashboard, {
      props: {
        seriesList: sampleSeries,
        savings: {
          originalBytes: 10 * 1024 * 1024,
          optimizedBytes: 4 * 1024 * 1024,
          savedBytes: 6 * 1024 * 1024,
          savedPercent: 60.0,
          optimizedSeriesCount: 1,
          totalSeriesCount: 2,
          outputFormat: 'webp'
        },
        integrityReport: null,
        activeFilter: 'all'
      }
    })

    expect(wrapper.text()).toContain('30')
    expect(wrapper.text()).toContain('3.00 MB')
    expect(wrapper.text()).toContain('6.00 MB')
    expect(wrapper.text()).toContain('-60.0%')

    await wrapper.get('[data-testid="dashboard-alert-no-cover"]').trigger('click')
    expect(wrapper.emitted('filter-select')?.[0]).toEqual(['no-cover'])

    await wrapper.get('[data-testid="dashboard-alert-no-xml"]').trigger('click')
    expect(wrapper.emitted('filter-select')?.[1]).toEqual(['no-xml'])

    await wrapper.get('[data-testid="dashboard-alert-integrity"]').trigger('click')
    expect(wrapper.emitted('check-integrity')).toHaveLength(1)
  })
})
