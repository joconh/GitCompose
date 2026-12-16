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
