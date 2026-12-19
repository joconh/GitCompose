import { onMounted, onUnmounted } from 'vue'

/** The part of `document` polling relies on. */
export interface Page {
  hidden: boolean
  addEventListener(type: 'visibilitychange', listener: () => void): void
  removeEventListener(type: 'visibilitychange', listener: () => void): void
}

/**
 * Runs `task` every `intervalMs`, but never while the previous run is still
 * going (a slow agent would pile requests up) and not while the tab is hidden.
 * Coming back to the tab runs it at once, so the data is not stale.
 */
export function startPolling(
  task: () => unknown,
  intervalMs: number,
  page: Page = document,
): () => void {
  let running = false
  const tick = async () => {
    if (running || page.hidden) return
    running = true
    try {
      await task()
    } catch (error) {
      console.error(error)
    } finally {
      running = false
    }
  }
  const timer = setInterval(tick, intervalMs)
  page.addEventListener('visibilitychange', tick)
  return () => {
    clearInterval(timer)
    page.removeEventListener('visibilitychange', tick)
  }
}

export function usePolling(task: () => unknown, intervalMs: number) {
  let stop: (() => void) | undefined
  onMounted(() => {
    stop = startPolling(task, intervalMs)
  })
  onUnmounted(() => stop?.())
}
