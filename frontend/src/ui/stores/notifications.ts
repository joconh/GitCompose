import { defineStore } from 'pinia'
import { ref } from 'vue'

export const useNotificationStore = defineStore('notifications', () => {
  const messages = ref<{ id: number; text: string; kind: 'error' | 'success' }[]>([])
  let nextId = 0

  function add(text: string, kind: 'error' | 'success') {
    messages.value.push({ id: nextId++, text, kind })
  }
  function error(text: string) {
    add(text, 'error')
  }
  function success(text: string) {
    add(text, 'success')
  }
  function dismiss(id: number) {
    messages.value = messages.value.filter((m) => m.id !== id)
  }

  return { messages, error, success, dismiss }
})
