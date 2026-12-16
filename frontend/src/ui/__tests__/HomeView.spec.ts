import { describe, it, expect } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import HomeView from '../views/HomeView.vue'
import { button, fakeGateways, render } from './fakes'

const withServices = () => {
  const fakes = fakeGateways()
  fakes.gateways.services.listServices.mockResolvedValue([
    { name: 'api', status: 'running', lastUpdated: null },
    { name: 'db', status: 'failed', lastUpdated: null },
  ])
  return fakes
}

describe('HomeView', () => {
  it('shows the status and the services, most severe first', async () => {
    const { wrapper } = await render(HomeView, { fakes: withServices() })
    expect(wrapper.text()).toContain('Git-Compose Dashboard')
    expect(wrapper.text()).toContain('abcdef1')
    expect(wrapper.text()).toContain('Never')
    expect(wrapper.findAll('h3').map((h) => h.text()).slice(0, 2)).toEqual(['db', 'api'])
  })

  it('shows the agent version', async () => {
    const { wrapper } = await render(HomeView)
    expect(wrapper.find('[data-testid="agent-version"]').text()).toBe('v1.1.0')
  })

  it('searches and clears the filters from the empty state', async () => {
    const { wrapper } = await render(HomeView, { fakes: withServices() })
    await wrapper.find('input').setValue('zzz')
    expect(wrapper.text()).toContain('No services found')
    await button(wrapper, 'Clear filters').trigger('click')
    expect(wrapper.text()).toContain('api')
  })

  it('forces a sync', async () => {
    const { wrapper, gateways } = await render(HomeView)
    await button(wrapper, 'Force Sync').trigger('click')
    await flushPromises()
    expect(gateways.services.sync).toHaveBeenCalled()
    expect(gateways.services.getStatus).toHaveBeenCalledTimes(2)
  })

  it('prunes only after confirmation', async () => {
    const { wrapper, gateways } = await render(HomeView)
    await button(wrapper, 'System Maintenance').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('2 KB')
    await button(wrapper, 'Prune Now').trigger('click')
    expect(gateways.system.prune).not.toHaveBeenCalled()
    await button(wrapper, 'Yes, Prune').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Reclaimed Space: 1 KB')
    expect(wrapper.text()).toContain('Deleted Images: 3')
    expect(gateways.system.prune).toHaveBeenCalledWith(false)
  })

  it('deletes volumes only when explicitly chosen, and forgets the choice', async () => {
    const { wrapper, gateways } = await render(HomeView)
    await button(wrapper, 'System Maintenance').trigger('click')
    await flushPromises()
    await button(wrapper, 'Prune Now').trigger('click')
    await wrapper.find('input[type="checkbox"]').setValue(true)
    await button(wrapper, 'Cancel').trigger('click')
    await button(wrapper, 'Prune Now').trigger('click')
    const checkbox = wrapper.find<HTMLInputElement>('input[type="checkbox"]')
    expect(checkbox.element.checked).toBe(false)
    await checkbox.setValue(true)
    await button(wrapper, 'Yes, Prune').trigger('click')
    await flushPromises()
    expect(gateways.system.prune).toHaveBeenCalledWith(true)
  })
})
