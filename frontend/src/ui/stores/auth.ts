import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { atLeast, type Credentials, type Role, type Who } from '../../domain/account'
import { useGateways } from '../gateways'

export const useAuthStore = defineStore('auth', () => {
  const gateway = useGateways().auth
  /** `change`: signed in, but the password must be replaced before anything else. */
  const state = ref<'checking' | 'in' | 'change' | 'out'>('checking')
  const who = ref<Who | null>(null)

  const role = computed<Role>(() => who.value?.role ?? 'viewer')
  /** Whether the person may do what `needed` allows. The server decides in the end. */
  const can = (needed: Role) => atLeast(role.value, needed)

  function settle(found: Who | null) {
    who.value = found
    state.value = !found ? 'out' : found.mustChange ? 'change' : 'in'
  }

  async function check() {
    try {
      settle(await gateway.whoAmI())
    } catch (error) {
      console.error(error)
      settle(null)
    }
  }
  async function login(credentials: Credentials) {
    await gateway.login(credentials)
    await check()
  }
  async function logout() {
    try {
      await gateway.logout()
    } finally {
      settle(null)
    }
  }
  function sessionLost() {
    settle(null)
  }

  return { state, who, role, can, check, login, logout, sessionLost }
})
