import { beforeEach, describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import OrganizeDryRunModal, { type OrganizePreview } from './OrganizeDryRunModal.vue'

const samplePreview: OrganizePreview = {
  inboxPath: 'C:/PageVault/Inbox',
  libraryPath: 'C:/PageVault/Library',
  readyCount: 1,
  skippedCount: 1,
  items: [
    {
      sourceName: 'Series A',
      sourcePath: 'C:/PageVault/Inbox/Series A',
      destinationName: 'Series A (2)',
      destinationPath: 'C:/PageVault/Library/Series A (2)',
      kind: 'single',
      chapterCount: 1,
      chapters: [],
      emptySubfoldersIgnored: 0,
      pageCount: 14,
      willCreateCover: true,
      coverSourceName: '01.jpg',
      renamedOnConflict: true,
      status: 'ready',
      issue: null
    },
    {
      sourceName: 'Empty Folder',
      sourcePath: 'C:/PageVault/Inbox/Empty Folder',
      destinationName: '',
      destinationPath: '',
      kind: 'single',
      chapterCount: 0,
      chapters: [],
      emptySubfoldersIgnored: 0,
      pageCount: 0,
      willCreateCover: false,
      coverSourceName: null,
      renamedOnConflict: false,
      status: 'skipped',
      issue: 'no images found'
    }
  ]
}

const multiChapterPreview: OrganizePreview = {
  inboxPath: 'C:/PageVault/Inbox',
  libraryPath: 'C:/PageVault/Library',
  readyCount: 2,
  skippedCount: 0,
  items: [
    {
      sourceName: 'Manga One',
      sourcePath: 'C:/PageVault/Inbox/Manga One',
      destinationName: 'Manga One',
      destinationPath: 'C:/PageVault/Library/Manga One',
      kind: 'multi',
      chapterCount: 3,
      chapters: [
        { sourceName: '1', smartName: 'Chapter 1', replaceName: 'Chapter 1', pageCount: 10 },
        {
          sourceName: '1. Inicio da Aventura',
          smartName: 'Chapter 1 - Inicio da Aventura',
          replaceName: 'Chapter 2',
          pageCount: 12
        },
        {
          sourceName: 'Os 7 caminhos',
          smartName: 'Chapter 3 - Os 7 caminhos',
          replaceName: 'Chapter 3',
          pageCount: 8
        }
      ],
      emptySubfoldersIgnored: 1,
      pageCount: 30,
      willCreateCover: true,
      coverSourceName: '1/01.jpg',
      renamedOnConflict: false,
      status: 'ready',
      issue: null
    },
    {
      sourceName: 'Manga Two',
      sourcePath: 'C:/PageVault/Inbox/Manga Two',
      destinationName: 'Manga Two',
      destinationPath: 'C:/PageVault/Library/Manga Two',
      kind: 'multi',
      chapterCount: 2,
      chapters: [
        { sourceName: 'Prologue', smartName: 'Chapter 1 - Prologue', replaceName: 'Chapter 1', pageCount: 5 },
        { sourceName: '2', smartName: 'Chapter 2', replaceName: 'Chapter 2', pageCount: 7 }
      ],
      emptySubfoldersIgnored: 0,
      pageCount: 12,
      willCreateCover: false,
      coverSourceName: null,
      renamedOnConflict: false,
      status: 'ready',
      issue: null
    }
  ]
}

describe('OrganizeDryRunModal', () => {
  beforeEach(() => {
    useI18n().setLocale('en')
  })

  it('renders ready items, conflict rename badge, skipped reason, and unextracted archive hint', async () => {
    const wrapper = mount(OrganizeDryRunModal, {
      props: {
        preview: samplePreview,
        loading: false,
        error: null,
        unextractedArchiveCount: 2
      },
      global: { stubs: { Teleport: true } }
    })

    expect(wrapper.text()).toContain('1 ready')
    expect(wrapper.text()).toContain('1 skipped')
    expect(wrapper.text()).toContain('Series A (2)')
    expect(wrapper.text()).toContain('Renamed on conflict')
    expect(wrapper.text()).toContain('Creates cover.jpg from 01.jpg')
    expect(wrapper.text()).toContain('Skipped: no images found')
    expect(wrapper.text()).toContain('2 .zip/.cbz archive(s) in Inbox have not been extracted yet.')

    const openExtractorBtn = wrapper.findAll('button').find(b => b.text() === 'Open Extractor')
    await openExtractorBtn?.trigger('click')
    expect(wrapper.emitted('open-extract')).toHaveLength(1)

    const confirmBtn = wrapper.findAll('button').find(b => b.text() === 'Organize (1)')
    await confirmBtn?.trigger('click')
    expect(wrapper.emitted('confirm')).toEqual([[{ defaultMode: 'smart', seriesModes: {} }]])
  })

  it('disables confirm when readyCount is 0', () => {
    const wrapper = mount(OrganizeDryRunModal, {
      props: {
        preview: { ...samplePreview, readyCount: 0, items: [] },
        loading: false,
        error: null,
        unextractedArchiveCount: 0
      },
      global: { stubs: { Teleport: true } }
    })

    const confirmBtn = wrapper.findAll('button').find(b => b.text() === 'Organize (0)')
    expect(confirmBtn?.attributes('disabled')).toBeDefined()
  })

  it('defaults multi-chapter series to Smart, supports global mode pills and per-series overrides', async () => {
    const wrapper = mount(OrganizeDryRunModal, {
      props: {
        preview: multiChapterPreview,
        loading: false,
        error: null,
        unextractedArchiveCount: 0
      },
      global: { stubs: { Teleport: true } }
    })

    // Smart preview is shown by default
    expect(wrapper.text()).toContain('3 chapter(s) · 30 page(s)')
    expect(wrapper.text()).toContain('1 empty subfolder(s) ignored')
    expect(wrapper.text()).toContain('Chapter 1 - Inicio da Aventura')
    expect(wrapper.text()).toContain('Chapter 3 - Os 7 caminhos')

    // Apply global "Replace (Chapter N)" mode
    const replacePill = wrapper.findAll('button').find(b => b.text() === 'Replace (Chapter N)')
    await replacePill?.trigger('click')
    expect(wrapper.text()).not.toContain('Chapter 3 - Os 7 caminhos')

    // Override only Manga Two to "keep"
    const mangaTwoSelect = wrapper.find('select[aria-label="Chapter naming mode for Manga Two"]')
    await mangaTwoSelect.setValue('keep')
    expect(wrapper.text()).toContain('(unchanged)')

    const confirmBtn = wrapper.findAll('button').find(b => b.text() === 'Organize (2)')
    await confirmBtn?.trigger('click')
    expect(wrapper.emitted('confirm')).toEqual([
      [
        {
          defaultMode: 'replace',
          seriesModes: {
            'Manga One': 'replace',
            'Manga Two': 'keep'
          }
        }
      ]
    ])
  })
})
