import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { startPolling, type Page } from '../composables/usePolling'

function fakePage() {
  const listeners = new Set<() => void>()
  const page: Page & { show(): void; hide(): void } = {
    hidden: false,
    addEventListener: (_, listener) => listeners.add(listener),
    removeEventListener: (_, listener) => listeners.delete(listener),
    show() {
      page.hidden = false
      listeners.forEach((l) => l())
    },
    hide() {
      page.hidden = true
      listeners.forEach((l) => l())
    },
  }
  return { page, listeners }
}

describe('startPolling', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('runs the task on every interval', async () => {
    const task = vi.fn()
    const stop = startPolling(task, 1000, fakePage().page)
    await vi.advanceTimersByTimeAsync(3000)
    expect(task).toHaveBeenCalledTimes(3)
    stop()
  })

  it('does not start another run while the last one is going', async () => {
    let finish: () => void = () => {}
    const task = vi.fn(() => new Promise<void>((resolve) => (finish = resolve)))
    const stop = startPolling(task, 1000, fakePage().page)
    await vi.advanceTimersByTimeAsync(5000)
    expect(task).toHaveBeenCalledTimes(1)
    finish()
    await vi.advanceTimersByTimeAsync(1000)
    expect(task).toHaveBeenCalledTimes(2)
    stop()
  })

  it('keeps going after a run fails', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const task = vi.fn().mockRejectedValueOnce(new Error('down')).mockResolvedValue(undefined)
    const stop = startPolling(task, 1000, fakePage().page)
    await vi.advanceTimersByTimeAsync(3000)
    expect(task).toHaveBeenCalledTimes(3)
    stop()
  })

  it('rests while the tab is hidden and refreshes when it comes back', async () => {
    const { page } = fakePage()
    const task = vi.fn()
    const stop = startPolling(task, 1000, page)
    page.hide()
    await vi.advanceTimersByTimeAsync(5000)
    expect(task).not.toHaveBeenCalled()
    page.show()
    await vi.advanceTimersByTimeAsync(0)
    expect(task).toHaveBeenCalledTimes(1)
    stop()
  })

  it('stops for good', async () => {
    const { page, listeners } = fakePage()
    const task = vi.fn()
    startPolling(task, 1000, page)()
    await vi.advanceTimersByTimeAsync(5000)
    expect(task).not.toHaveBeenCalled()
    expect(listeners.size).toBe(0)
  })
})
