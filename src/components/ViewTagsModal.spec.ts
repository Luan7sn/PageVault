import { beforeEach, describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { useI18n } from '../composables/useI18n'
import ViewTagsModal from './ViewTagsModal.vue'

describe('ViewTagsModal', () => {
  beforeEach(() => {
    useI18n().setLocale('en')
  })

  it('displays tags in alphabetical order inside a grid and emits remove-tag', async () => {
    const wrapper = mount(ViewTagsModal, {
      props: {
        tags: ['Romance', 'action', 'Drama']
      },
      global: { stubs: { Teleport: true } }
    })

    const grid = wrapper.get('[data-testid="view-tags-grid"]')
    expect(grid.classes()).toContain('grid')

    const labels = grid.findAll('span.truncate').map(el => el.text())
    expect(labels).toEqual(['action', 'Drama', 'Romance'])

    const removeAction = wrapper.get('button[aria-label="Remove tag action"]')
    await removeAction.trigger('click')
    expect(wrapper.emitted('remove-tag')).toEqual([['action']])
  })

  it('shows empty state when no tags are present', () => {
    const wrapper = mount(ViewTagsModal, {
      props: { tags: [] },
      global: { stubs: { Teleport: true } }
    })

    expect(wrapper.text()).toContain('No tags have been added yet.')
  })
})
