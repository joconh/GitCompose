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

  it('offers the output as plain text, without colour codes, and keeps it bounded', async () => {
    const { wrapper, logHandlers } = await render(LogsTab, { props })
    expect(wrapper.find('[role="log"]').exists()).toBe(false)

    logHandlers[0].onData('\x1b[32mstarted\x1b[0m\r\nlisten')
    logHandlers[0].onData('ing on 80\n')
    const toggle = wrapper.findAll('button').find((b) => b.text() === 'Text view')!
    expect(toggle.attributes('aria-pressed')).toBe('false')
    await toggle.trigger('click')
    const log = wrapper.find('[role="log"]')
    expect(toggle.attributes('aria-pressed')).toBe('true')
    expect(log.text()).toBe('started\nlistening on 80')
    expect(log.attributes('aria-live')).toBe('off')

    // New output reaches the view, a moment later.
    logHandlers[0].onData('more\n')
    await vi.advanceTimersByTimeAsync(600)
    expect(wrapper.find('[role="log"]').text()).toBe('started\nlistening on 80\nmore')

    const flood = Array.from({ length: 1500 }, (_, i) => `line ${i}`).join('\n') + '\n'
    logHandlers[0].onData(flood)
    await vi.advanceTimersByTimeAsync(600)
    const shown = wrapper.find('[role="log"]').text().split('\n')
    expect(shown).toHaveLength(1000)
    expect(shown[999]).toBe('line 1499')
  })
})
