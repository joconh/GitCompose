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
})
