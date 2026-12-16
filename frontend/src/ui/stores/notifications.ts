import { defineStore } from 'pinia'
import { ref } from 'vue'

export const useNotificationStore = defineStore('notifications', () => {
  const messages = ref<{ id: number; text: string }[]>([])
  let nextId = 0

  function error(text: string) {
    messages.value.push({ id: nextId++, text })
  }
  function dismiss(id: number) {
    messages.value = messages.value.filter((m) => m.id !== id)
  }

  return { messages, error, dismiss }
})
