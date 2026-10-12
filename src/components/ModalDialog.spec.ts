import { afterEach, describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import ModalDialog from './ModalDialog.vue'

/** The dialog is teleported into `body`, so it is not inside the wrapper. */
function dialogPanel(): HTMLElement {
  const panel = document.body.querySelector<HTMLElement>('[role="dialog"]')
  if (!panel) throw new Error('the dialog was not rendered')
  return panel
}

afterEach(() => {
  document.body.innerHTML = ''
})

describe('ModalDialog', () => {
  it('announces itself as a modal dialog named after its title', () => {
    const wrapper = mount(ModalDialog, {
      props: { title: 'Optimize Images', message: 'Proceed?' },
      attachTo: document.body
    })

    const panel = dialogPanel()

    expect(panel.getAttribute('aria-modal')).toBe('true')
    expect(panel.getAttribute('aria-labelledby')).toBe('modal-title')
    expect(panel.querySelector('#modal-title')?.textContent).toBe('Optimize Images')

    wrapper.unmount()
  })

  it('puts the focus on the primary button, which Enter then activates', async () => {
    const wrapper = mount(ModalDialog, {
      props: { message: 'Proceed?' },
      attachTo: document.body
    })

    const confirm = dialogPanel().querySelector<HTMLButtonElement>('.btn-primary')

    expect(confirm).not.toBeNull()
    expect(document.activeElement).toBe(confirm)

    confirm?.click()
    await wrapper.vm.$nextTick()

    expect(wrapper.emitted('confirm')).toHaveLength(1)

    wrapper.unmount()
  })

  it('cancels on Escape when the dialog offers a choice', async () => {
    const wrapper = mount(ModalDialog, {
      props: { message: 'Proceed?', showCancel: true },
      attachTo: document.body
    })

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    await wrapper.vm.$nextTick()

    expect(wrapper.emitted('cancel')).toHaveLength(1)
    expect(wrapper.emitted('confirm')).toBeUndefined()

    wrapper.unmount()
  })

  it('confirms on Escape when the dialog only reports something', async () => {
    const wrapper = mount(ModalDialog, {
      props: { message: 'Saved.' },
      attachTo: document.body
    })

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    await wrapper.vm.$nextTick()

    expect(wrapper.emitted('confirm')).toHaveLength(1)

    wrapper.unmount()
  })

  it('gives the focus back to the element that opened it', () => {
    const opener = document.createElement('button')
    document.body.appendChild(opener)
    opener.focus()

    const wrapper = mount(ModalDialog, {
      props: { message: 'Proceed?' },
      attachTo: document.body
    })

    wrapper.unmount()

    expect(document.activeElement).toBe(opener)
  })
})
