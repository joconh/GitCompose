import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import LogsTab from '../components/detail/LogsTab.vue'
import { useAuthStore } from '../stores/auth'
import { aContainer, fakeGateways, render } from './fakes'

const terminal = vi.hoisted(() => ({
  loadAddon: vi.fn(), open: vi.fn(), clear: vi.fn(), write: vi.fn(), writeln: vi.fn(), dispose: vi.fn(),
}))
vi.mock('xterm', () => ({ Terminal: vi.fn(function () { return terminal }) }))
vi.mock('@xterm/addon-fit', () => ({ FitAddon: vi.fn(function () { return { fit: vi.fn() } }) }))

const props = { containers: [aContainer()], modelValue: 'abc' }

describe('LogsTab', () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    vi.clearAllMocks()
  })
  afterEach(() => vi.useRealTimers())

  it('follows the logs of the chosen container', async () => {
    const { gateways } = await render(LogsTab, { props })
    expect(gateways.logs.follow).toHaveBeenCalledWith('abc', expect.any(Object))
  })

  it('follows again after the stream drops, with a growing pause', async () => {
    const { gateways, logHandlers } = await render(LogsTab, { props })
    logHandlers[0].onClose()
    await flushPromises()
    expect(gateways.logs.follow).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(1000)
    expect(gateways.logs.follow).toHaveBeenCalledTimes(2)
    logHandlers[1].onClose()
    await flushPromises()
    await vi.advanceTimersByTimeAsync(1000)
    expect(gateways.logs.follow).toHaveBeenCalledTimes(2)
    await vi.advanceTimersByTimeAsync(1000)
    expect(gateways.logs.follow).toHaveBeenCalledTimes(3)
  })

  it('goes back to the login instead of retrying when the session ended', async () => {
    const fakes = fakeGateways()
    const { gateways, logHandlers } = await render(LogsTab, { props, fakes })
    gateways.auth.hasSession.mockResolvedValue(false)
    logHandlers[0].onClose()
    await flushPromises()
    await vi.advanceTimersByTimeAsync(60000)
    expect(useAuthStore().state).toBe('out')
    expect(gateways.logs.follow).toHaveBeenCalledTimes(1)
  })

  it('gives up after a number of tries, and Reconnect starts afresh', async () => {
    const { wrapper, gateways, logHandlers } = await render(LogsTab, { props })
    for (let i = 0; i < 9; i++) {
      logHandlers[logHandlers.length - 1].onClose()
      await flushPromises()
      await vi.advanceTimersByTimeAsync(20000)
    }
    const stopped = gateways.logs.follow.mock.calls.length
    await vi.advanceTimersByTimeAsync(60000)
    expect(gateways.logs.follow).toHaveBeenCalledTimes(stopped)
    await wrapper.find('button').trigger('click')
    expect(gateways.logs.follow).toHaveBeenCalledTimes(stopped + 1)
  })

  it('stops retrying when it goes away', async () => {
    const { wrapper, gateways, logHandlers } = await render(LogsTab, { props })
    logHandlers[0].onClose()
    await flushPromises()
    wrapper.unmount()
    await vi.advanceTimersByTimeAsync(60000)
    expect(gateways.logs.follow).toHaveBeenCalledTimes(1)
  })
})
