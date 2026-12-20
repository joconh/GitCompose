import { describe, it, expect, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import App from '../App.vue'
import { useAuthStore } from '../stores/auth'
import { useStatusStore } from '../stores/status'
import { button, fakeGateways, render } from './fakes'

const loggedOut = () => {
  const fakes = fakeGateways()
  fakes.gateways.auth.whoAmI.mockResolvedValue(null)
  return fakes
}

describe('App', () => {
  it('warns when the agent stops answering and clears the warning when it is back', async () => {
    const { wrapper, gateways } = await render(App)
    const store = useStatusStore()
    expect(wrapper.find('[role="status"]').exists()).toBe(false)
    vi.spyOn(console, 'error').mockImplementation(() => {})
    gateways.services.getStatus.mockRejectedValueOnce(new Error('down'))
    await store.fetchStatus()
    await flushPromises()
    expect(wrapper.find('[role="status"]').text()).toContain('not answering')
    await store.fetchStatus()
    await flushPromises()
    expect(wrapper.find('[role="status"]').exists()).toBe(false)
  })

  it('asks for the token without a session', async () => {
    const { wrapper, gateways } = await render(App, { fakes: loggedOut() })
    expect(wrapper.find('input[type="password"]').exists()).toBe(true)
    expect(gateways.services.getStatus).not.toHaveBeenCalled()
  })

  it('shows the dashboard after logging in', async () => {
    const fakes = loggedOut()
    const { wrapper, gateways } = await render(App, { fakes })
    // From now on the server knows the session.
    gateways.auth.whoAmI.mockResolvedValue({ username: 'admin-token', role: 'admin', source: 'token', mustChange: false })
    await wrapper.find('input[type="password"]').setValue('tok')
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(gateways.auth.login).toHaveBeenCalledWith({ token: 'tok' })
    expect(wrapper.find('form').exists()).toBe(false)
  })

  it('explains a rejected token', async () => {
    const fakes = loggedOut()
    fakes.gateways.auth.login.mockRejectedValue(new Error('Authentication required'))
    const { wrapper } = await render(App, { fakes })
    await wrapper.find('input[type="password"]').setValue('bad')
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(wrapper.text()).toContain('Login failed')
  })

  it('logs out, and returns to the login when the session is lost', async () => {
    const { wrapper, gateways } = await render(App)
    await button(wrapper, 'Log out').trigger('click')
    await flushPromises()
    expect(gateways.auth.logout).toHaveBeenCalled()
    expect(wrapper.find('form').exists()).toBe(true)

    useAuthStore().state = 'in'
    await flushPromises()
    useAuthStore().sessionLost()
    await flushPromises()
    expect(wrapper.find('form').exists()).toBe(true)
  })
})
