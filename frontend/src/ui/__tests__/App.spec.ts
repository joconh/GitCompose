import { describe, it, expect } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import App from '../App.vue'
import { useAuthStore } from '../stores/auth'
import { button, fakeGateways, render } from './fakes'

const loggedOut = () => {
  const fakes = fakeGateways()
  fakes.gateways.auth.hasSession.mockResolvedValue(false)
  return fakes
}

describe('App', () => {
  it('asks for the token without a session', async () => {
    const { wrapper, gateways } = await render(App, { fakes: loggedOut() })
    expect(wrapper.find('input[type="password"]').exists()).toBe(true)
    expect(gateways.services.getStatus).not.toHaveBeenCalled()
  })

  it('shows the dashboard after logging in', async () => {
    const { wrapper, gateways } = await render(App, { fakes: loggedOut() })
    await wrapper.find('input[type="password"]').setValue('tok')
    await wrapper.find('form').trigger('submit')
    await flushPromises()
    expect(gateways.auth.login).toHaveBeenCalledWith('tok')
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
