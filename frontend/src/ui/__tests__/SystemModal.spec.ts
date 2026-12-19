import { describe, expect, it } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import SystemModal from '../components/SystemModal.vue'
import { render } from './fakes'

describe('SystemModal', () => {
  it('is a labelled dialog that Escape closes', async () => {
    const { wrapper } = await render(SystemModal, { props: { isOpen: false } })
    await wrapper.setProps({ isOpen: true })
    await flushPromises()
    const dialog = wrapper.find('[role="dialog"]')
    expect(dialog.attributes('aria-modal')).toBe('true')
    expect(wrapper.find(`#${dialog.attributes('aria-labelledby')}`).text()).toContain('System Maintenance')
    expect(wrapper.find('button[aria-label="Dismiss"]').exists()).toBe(true)

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(wrapper.emitted('close')).toHaveLength(1)
  })

  it('Escape backs out of the confirmation before closing', async () => {
    const { wrapper } = await render(SystemModal, { props: { isOpen: false } })
    await wrapper.setProps({ isOpen: true })
    await flushPromises()
    await wrapper.findAll('button').find((b) => b.text().includes('Prune Now'))!.trigger('click')
    expect(wrapper.text()).toContain('Are you absolutely sure?')
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    await flushPromises()
    expect(wrapper.text()).not.toContain('Are you absolutely sure?')
    expect(wrapper.emitted('close')).toBeUndefined()
  })

  it('keeps Tab inside the dialog and gives focus back when it closes', async () => {
    const opener = document.createElement('button')
    document.body.appendChild(opener)
    opener.focus()
    const { wrapper } = await render(SystemModal, { props: { isOpen: false }, attach: true })
    await wrapper.setProps({ isOpen: true })
    await flushPromises()
    const dialog = wrapper.find('[role="dialog"]').element as HTMLElement
    const inside = Array.from(dialog.querySelectorAll<HTMLElement>('button:not([disabled])'))
    const last = inside[inside.length - 1]

    last.focus()
    const forward = new KeyboardEvent('keydown', { key: 'Tab', cancelable: true })
    window.dispatchEvent(forward)
    expect(forward.defaultPrevented).toBe(true)
    expect(document.activeElement).toBe(inside[0])

    inside[0].focus()
    const backward = new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, cancelable: true })
    window.dispatchEvent(backward)
    expect(backward.defaultPrevented).toBe(true)
    expect(document.activeElement).toBe(last)

    await wrapper.setProps({ isOpen: false })
    expect(document.activeElement).toBe(opener)
    wrapper.unmount()
    opener.remove()
  })
})
