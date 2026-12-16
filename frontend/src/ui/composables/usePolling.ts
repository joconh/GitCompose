import { onMounted, onUnmounted } from 'vue'

export function usePolling(task: () => void, intervalMs: number) {
  let timer: ReturnType<typeof setInterval> | undefined
  onMounted(() => {
    timer = setInterval(task, intervalMs)
  })
  onUnmounted(() => clearInterval(timer))
}
