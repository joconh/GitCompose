import { defineStore } from 'pinia'
import { ref } from 'vue'
import { useGateways } from '../gateways'

export const useAuthStore = defineStore('auth', () => {
  const gateway = useGateways().auth
  const state = ref<'checking' | 'in' | 'out'>('checking')

  async function check() {
    try {
      state.value = (await gateway.hasSession()) ? 'in' : 'out'
    } catch (error) {
      console.error(error)
      state.value = 'out'
    }
  }
  async function login(token: string) {
    await gateway.login(token)
    state.value = 'in'
  }
  async function logout() {
    try {
      await gateway.logout()
    } finally {
      state.value = 'out'
    }
  }
  function sessionLost() {
    state.value = 'out'
  }

  return { state, check, login, logout, sessionLost }
})
