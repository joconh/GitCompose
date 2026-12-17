import { describe, it, expect } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import ServiceCard from '../components/ServiceCard.vue'
import { useNotificationStore } from '../stores/notifications'
import { button, fakeGateways, render } from './fakes'

const service = { name: 'test-service', status: 'running', lastUpdated: '2023-01-01T12:00:00Z' }

describe('ServiceCard', () => {
  it('renders the service name', async () => {
    const { wrapper } = await render(ServiceCard, { props: { service } })
    expect(wrapper.text()).toContain('test-service')
  })

  it.each([
    ['running', 'text-green-300'],
    ['unhealthy', 'text-red-300'],
    ['partial', 'text-yellow-300'],
  ])('colours the %s badge', async (status, colour) => {
    const { wrapper } = await render(ServiceCard, { props: { service: { ...service, status } } })
    expect(wrapper.find(`span.${colour}`).text()).toBe(status)
  })

  it('redeploys without opening the detail page', async () => {
    const { wrapper, gateways, router } = await render(ServiceCard, { props: { service } })
    await button(wrapper, 'Redeploy').trigger('click')
    await flushPromises()
    expect(gateways.services.deploy).toHaveBeenCalledWith('test-service')
    expect(router.currentRoute.value.path).toBe('/')
  })

  it('opens the detail page on click', async () => {
    const { wrapper, router } = await render(ServiceCard, { props: { service } })
    await wrapper.trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/service/test-service')
  })

  it('reports a failed deploy', async () => {
    const fakes = fakeGateways()
    fakes.gateways.services.deploy.mockRejectedValue(new Error('boom'))
    const { wrapper } = await render(ServiceCard, { props: { service }, fakes })
    await button(wrapper, 'Redeploy').trigger('click')
    await flushPromises()
    expect(useNotificationStore().messages.map((m) => m.text)).toEqual(['Deploy failed: boom'])
  })
})

describe('ServiceCard sync state', () => {
  it('shows nothing until the sync state is known', async () => {
    const { wrapper } = await render(ServiceCard, { props: { service } })
    expect(wrapper.find('[data-testid="sync-state"]').exists()).toBe(false)
  })

  it.each([
    ['synced', 'Synced', 'text-green-300'],
    ['out_of_sync', 'Out of sync', 'text-yellow-300'],
    ['failed', 'Failed', 'text-red-300'],
    ['progressing', 'Progressing', 'text-blue-300'],
  ])('shows %s', async (state, label, colour) => {
    const fakes = fakeGateways()
    fakes.gateways.services.listSyncStates.mockResolvedValue({ 'test-service': { state, policy: 'automatic', pausedAt: null, secretsChanged: false } })
    const { wrapper } = await render(ServiceCard, { props: { service }, fakes })
    const store = (await import('../stores/status')).useStatusStore()
    await store.fetchSyncStates()
    await flushPromises()
    const badge = wrapper.find('[data-testid="sync-state"]')
    expect(badge.text()).toBe(label)
    expect(badge.classes()).toContain(colour)
  })

  it.each([
    ['manual', true],
    ['automatic', false],
  ])('shows the policy badge only for a manual service (%s)', async (policy, shown) => {
    const fakes = fakeGateways()
    fakes.gateways.services.listSyncStates.mockResolvedValue({ 'test-service': { state: 'synced', policy, pausedAt: null, secretsChanged: false } })
    const { wrapper } = await render(ServiceCard, { props: { service }, fakes })
    const store = (await import('../stores/status')).useStatusStore()
    await store.fetchSyncStates()
    await flushPromises()
    expect(wrapper.find('[data-testid="sync-policy"]').exists()).toBe(shown)
  })

  it('says where a paused service is held', async () => {
    const fakes = fakeGateways()
    fakes.gateways.services.listSyncStates.mockResolvedValue({
      'test-service': { state: 'out_of_sync', policy: 'automatic', pausedAt: 'abcdef1234567890', secretsChanged: false },
    })
    const { wrapper } = await render(ServiceCard, { props: { service }, fakes })
    const store = (await import('../stores/status')).useStatusStore()
    await store.fetchSyncStates()
    await flushPromises()
    expect(wrapper.find('[data-testid="paused"]').text()).toBe('Paused at abcdef1')
  })

  it('flags a changed secret and a newer image', async () => {
    const fakes = fakeGateways()
    fakes.gateways.services.listSyncStates.mockResolvedValue({
      'test-service': { state: 'out_of_sync', policy: 'automatic', pausedAt: null, secretsChanged: true },
    })
    fakes.gateways.services.listImageUpdates.mockResolvedValue({ 'test-service': ['nginx:1'] })
    const { wrapper } = await render(ServiceCard, { props: { service }, fakes })
    const store = (await import('../stores/status')).useStatusStore()
    await store.fetchSyncStates()
    await store.fetchImageUpdates()
    await flushPromises()
    expect(wrapper.find('[data-testid="secrets-changed"]').text()).toBe('Secret changed')
    const update = wrapper.find('[data-testid="image-update"]')
    expect(update.text()).toBe('Update available')
    expect(update.attributes('title')).toContain('nginx:1')
  })

  it('shows neither flag when there is nothing to flag', async () => {
    const { wrapper } = await render(ServiceCard, { props: { service } })
    await flushPromises()
    expect(wrapper.find('[data-testid="secrets-changed"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="image-update"]').exists()).toBe(false)
  })
})
