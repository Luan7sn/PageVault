import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import type { DoujinshiInfo } from '../types/doujinshi'
import ComicInfoForm from './ComicInfoForm.vue'
import fixtureXml from '../utils/__fixtures__/ComicInfo.xml?raw'

const readTextFile = vi.fn()
const writeTextFile = vi.fn()
const requestMetadata = vi.fn()
const requestNiyaniyaMetadata = vi.fn()

vi.mock('@tauri-apps/plugin-fs', () => ({
  readTextFile: (...args: unknown[]) => readTextFile(...args),
  writeTextFile: (...args: unknown[]) => writeTextFile(...args)
}))

vi.mock('../services/api', () => ({
  requestMetadata: (...args: unknown[]) => requestMetadata(...args),
  requestNiyaniyaMetadata: (...args: unknown[]) => requestNiyaniyaMetadata(...args)
}))

vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }))

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
  isTauri: () => true
}))

const doujinshi: DoujinshiInfo = {
  name: 'Arora Girls Surprise',
  path: 'C:/Mihon Room/Biblioteca/Arora Girls Surprise',
  chapters: [
    {
      name: 'Chapter 1',
      path: 'C:/Mihon Room/Biblioteca/Arora Girls Surprise/Chapter 1',
      images: ['001.webp', '002.webp']
    }
  ],
  coverPath: 'C:/Mihon Room/Biblioteca/Arora Girls Surprise/cover.webp',
  totalPages: 30,
  hasExistingXml: true,
  existingXmlPath: 'C:/Mihon Room/Biblioteca/Arora Girls Surprise/ComicInfo.xml'
}

describe('ComicInfoForm', () => {
  beforeEach(() => {
    readTextFile.mockReset().mockResolvedValue(fixtureXml)
    writeTextFile.mockReset()
    requestMetadata.mockReset()
    requestNiyaniyaMetadata.mockReset()
  })

  it('fills the fields from the ComicInfo.xml of the entry being edited', async () => {
    const wrapper = mount(ComicInfoForm, { props: { doujinshi } })
    await flushPromises()

    expect(readTextFile).toHaveBeenCalledWith(doujinshi.existingXmlPath)
    expect(wrapper.get<HTMLInputElement>('#title').element.value).toBe('Arora Girls Surprise')
    expect(wrapper.get<HTMLInputElement>('#artists').element.value).toBe('hayashi')
    expect(wrapper.get<HTMLInputElement>('#groups').element.value).toBe('service heaven')
    expect(wrapper.get<HTMLInputElement>('#url-input').element.value).toBe('https://exhentai.org/g/1051570/958ac96a85/')
    expect(wrapper.get<HTMLSelectElement>('#status').element.value).toBe('Completed')
    expect(wrapper.get<HTMLInputElement>('#languages-input').element.value).toBe('english')
    expect(wrapper.get<HTMLTextAreaElement>('#tags-input').element.value).toContain('ahegao')
    // The file is the source of truth for the page count, not the scanned folder.
    expect(wrapper.get<HTMLInputElement>('#pages-input').element.value).toBe('23')
  })

  it('trims the fields that ask for it and leaves the others untouched', async () => {
    const wrapper = mount(ComicInfoForm, { props: { doujinshi: null } })

    const title = wrapper.get<HTMLInputElement>('#title')
    await title.setValue('  A padded title  ')
    expect(title.element.value).toBe('A padded title')

    const characters = wrapper.get<HTMLInputElement>('#characters')
    await characters.setValue('  A padded name  ')
    expect(characters.element.value).toBe('  A padded name  ')
  })

  it('keeps the page count read only inside an entry and editable outside one', async () => {
    const inside = mount(ComicInfoForm, { props: { doujinshi } })
    await flushPromises()

    expect(inside.get<HTMLInputElement>('#pages-input').element.readOnly).toBe(true)
    expect(inside.text()).toContain('Back to list')

    const outside = mount(ComicInfoForm, { props: { doujinshi: null } })

    expect(outside.get<HTMLInputElement>('#pages-input').element.readOnly).toBe(false)
    expect(outside.text()).not.toContain('Back to list')
  })

  it('filters the tags and reports the ones the reader does not know', async () => {
    const wrapper = mount(ComicInfoForm, { props: { doujinshi: null } })

    await wrapper.get<HTMLTextAreaElement>('#tags-input').setValue('ahegao, totally made up')
    const filterTags = wrapper.findAll('button').find(button => button.text() === 'Filter Tags')
    await filterTags?.trigger('click')

    expect(wrapper.get<HTMLTextAreaElement>('#tags-input').element.value).toBe('ahegao')
    expect(wrapper.text()).toContain('totally made up')
  })

  it('merges tags, artists, groups, parodies and characters from the secondary links', async () => {
    requestMetadata.mockResolvedValue({
      tags: [
        'artist:new artist',
        'artist:hayashi',
        'group:new group',
        'parody:touhou',
        'character:reimu',
        'female:sole female'
      ]
    })

    const wrapper = mount(ComicInfoForm, { props: { doujinshi: null } })

    await wrapper.get<HTMLInputElement>('#artists').setValue('hayashi')
    await wrapper.get<HTMLInputElement>('#groups').setValue('service heaven')
    await wrapper.get<HTMLInputElement>('#parodies').setValue('pokemon, original')
    await wrapper.get<HTMLInputElement>('#characters').setValue('lana')
    await wrapper.get<HTMLTextAreaElement>('#tags-input').setValue('ahegao')
    await wrapper
      .get<HTMLTextAreaElement>('#secondary-links')
      .setValue('https://e-hentai.org/g/1051570/958ac96a85/')

    const merge = wrapper.findAll('button').find(button => button.text() === 'Merge Data')
    await merge?.trigger('click')
    await flushPromises()

    expect(requestMetadata).toHaveBeenCalledWith(1051570, '958ac96a85')
    expect(wrapper.get<HTMLInputElement>('#artists').element.value).toBe('hayashi, new artist')
    expect(wrapper.get<HTMLInputElement>('#groups').element.value).toBe('new group, service heaven')
    // The default `original` is dropped as soon as a link names a real parody.
    expect(wrapper.get<HTMLInputElement>('#parodies').element.value).toBe('pokemon, touhou')
    expect(wrapper.get<HTMLInputElement>('#characters').element.value).toBe('lana, reimu')
    expect(wrapper.get<HTMLTextAreaElement>('#tags-input').element.value).toBe('ahegao, sole female')
    expect(document.body.textContent).toContain('Metadata merged from 1 link(s).')
  })

  it('keeps the default original when a secondary link brings no parody', async () => {
    requestMetadata.mockResolvedValue({ tags: ['female:sole female'] })

    const wrapper = mount(ComicInfoForm, { props: { doujinshi: null } })

    await wrapper
      .get<HTMLTextAreaElement>('#secondary-links')
      .setValue('https://e-hentai.org/g/1051570/958ac96a85/')

    const merge = wrapper.findAll('button').find(button => button.text() === 'Merge Data')
    await merge?.trigger('click')
    await flushPromises()

    expect(wrapper.get<HTMLInputElement>('#parodies').element.value).toBe('original')
    expect(wrapper.get<HTMLTextAreaElement>('#tags-input').element.value).toBe('sole female')
  })

  it('writes the ComicInfo.xml of the entry when the form is submitted', async () => {
    const wrapper = mount(ComicInfoForm, { props: { doujinshi } })
    await flushPromises()

    // jsdom does not submit a form when its submit button is clicked, so the
    // event a browser would fire is dispatched straight at the form.
    await wrapper.get('form').trigger('submit')
    await flushPromises()

    expect(writeTextFile).toHaveBeenCalledTimes(1)
    expect(writeTextFile.mock.calls[0][0]).toBe(doujinshi.existingXmlPath)
    expect(writeTextFile.mock.calls[0][1]).toContain('<Series>Arora Girls Surprise</Series>')
  })
})
