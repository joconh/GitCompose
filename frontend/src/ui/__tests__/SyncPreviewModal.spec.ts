import { describe, expect, it } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import SyncPreviewModal from '../components/SyncPreviewModal.vue'
import { render } from './fakes'

const open = async (preview?: unknown, failure?: Error) => {
  const rendered = await render(SyncPreviewModal, { props: { isOpen: false }, attach: true })
  if (preview) rendered.gateways.services.previewSync.mockResolvedValue(preview as never)
  if (failure) rendered.gateways.services.previewSync.mockRejectedValue(failure)
  await rendered.wrapper.setProps({ isOpen: true })
  await flushPromises()
  return rendered
}

describe('SyncPreviewModal', () => {
  it('is a labelled dialog that says when Git has nothing new', async () => {
    const { wrapper, gateways } = await open()
    const dialog = wrapper.find('[role="dialog"]')
    expect(dialog.attributes('aria-modal')).toBe('true')
    expect(wrapper.find(`#${dialog.attributes('aria-labelledby')}`).text()).toContain('Preview')
    expect(gateways.services.previewSync).toHaveBeenCalledTimes(1)
    expect(wrapper.find('[data-testid="preview-empty"]').exists()).toBe(true)
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(wrapper.emitted('close')).toHaveLength(1)
    wrapper.unmount()
  })

  it('lists each service with what would happen and the files behind it', async () => {
    const { wrapper } = await open({
      upToDate: false,
      from: { hash: 'abcdef123', message: 'old' },
      to: { hash: '1234567ff', message: 'bump web' },
      rewritten: false,
      services: [
        { name: 'web', action: 'recreate', files: ['web/nginx.conf'] },
        { name: 'db', action: 'held_manual', files: ['db/docker-compose.yml'] },
        { name: 'old', action: 'removed', files: [] },
      ],
    })
    const items = wrapper.findAll('[data-testid="preview-service"]')
    expect(items).toHaveLength(3)
    expect(items[0].text()).toContain('web')
    expect(items[0].text()).toContain('Deploy, recreating containers')
    expect(items[0].text()).toContain('web/nginx.conf')
    expect(items[1].text()).toContain('Held back: manual sync')
    expect(items[2].text()).toContain('Removed from Git')
    expect(wrapper.text()).toContain('abcdef1')
    expect(wrapper.text()).toContain('1234567')
    expect(wrapper.text()).toContain('bump web')
    expect(wrapper.text()).toContain('Nothing has been deployed')
    expect(wrapper.find('[data-testid="preview-rewritten"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('warns when the upstream was rewritten', async () => {
    const { wrapper } = await open({
      upToDate: false, from: { hash: 'a', message: '' }, to: { hash: 'b', message: '' }, rewritten: true, services: [],
    })
    expect(wrapper.find('[data-testid="preview-rewritten"]').text()).toContain('reset the clone')
    expect(wrapper.text()).toContain('No service is affected')
    wrapper.unmount()
  })

  it('shows why it failed', async () => {
    const { wrapper } = await open(undefined, new Error('The local clone has diverged'))
    expect(wrapper.find('[data-testid="preview-error"]').text()).toContain('diverged')
    wrapper.unmount()
  })

  it('asks again each time it opens', async () => {
    const { wrapper, gateways } = await open()
    await wrapper.setProps({ isOpen: false })
    await wrapper.setProps({ isOpen: true })
    await flushPromises()
    expect(gateways.services.previewSync).toHaveBeenCalledTimes(2)
    wrapper.unmount()
  })
})
