<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import type { AuthOptions } from '../../domain/account'
import { useGateways } from '../gateways'
import { useAuthStore } from '../stores/auth'

const auth = useAuthStore()
const { auth: gateway } = useGateways()

const options = ref<AuthOptions>({ users: false, passwordLogin: true, oidcName: null })
/** Which form is shown: a person's account, or the admin token. */
const useToken = ref(false)
const username = ref('')
const password = ref('')
const token = ref('')
const failure = ref<string | null>(null)
const busy = ref(false)

const withAccounts = computed(() => options.value.users && options.value.passwordLogin)
const tokenForm = computed(() => !withAccounts.value || useToken.value)

onMounted(async () => {
  try {
    options.value = await gateway.options()
  } catch (error) {
    // Without the answer, the token form is what has always worked.
    console.error(error)
  }
  // The identity provider sends the browser back with the reason it failed.
  const params = new URLSearchParams(window.location.search)
  const reason = params.get('login_error')
  if (reason) {
    failure.value = reason
    window.history.replaceState(null, '', window.location.pathname)
  }
})

const submit = async () => {
  busy.value = true
  failure.value = null
  try {
    await auth.login(tokenForm.value
      ? { token: token.value }
      : { username: username.value, password: password.value })
  } catch (error) {
    console.error(error)
    failure.value = tokenForm.value ? 'Login failed. Check the token.' : 'Login failed. Check the username and password.'
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="flex justify-center pt-24">
    <div class="w-full max-w-sm bg-gray-800 border border-gray-700 rounded-lg p-6 space-y-4">
      <h1 class="text-2xl font-bold text-blue-400">Git-Compose</h1>

      <a
        v-if="options.oidcName"
        href="/api/v1/oidc/login"
        data-testid="oidc-login"
        class="block w-full text-center px-4 py-2 bg-blue-600 hover:bg-blue-700 rounded text-sm font-medium"
      >
        Sign in with {{ options.oidcName }}
      </a>
      <p v-if="options.oidcName" class="text-center text-xs text-gray-500">or</p>

      <form class="space-y-4" @submit.prevent="submit">
        <template v-if="tokenForm">
          <label class="block text-sm text-gray-400">
            Admin token
            <input
              v-model="token"
              type="password"
              autocomplete="current-password"
              required
              class="mt-1 w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 px-3 focus:ring-2 focus:ring-blue-500 outline-none"
            >
          </label>
        </template>
        <template v-else>
          <label class="block text-sm text-gray-400">
            Username
            <input
              v-model="username"
              type="text"
              autocomplete="username"
              required
              class="mt-1 w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 px-3 focus:ring-2 focus:ring-blue-500 outline-none"
            >
          </label>
          <label class="block text-sm text-gray-400">
            Password
            <input
              v-model="password"
              type="password"
              autocomplete="current-password"
              required
              class="mt-1 w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 px-3 focus:ring-2 focus:ring-blue-500 outline-none"
            >
          </label>
        </template>
        <p v-if="failure" class="text-sm text-red-400" role="alert" data-testid="login-error">{{ failure }}</p>
        <button type="submit" :disabled="busy" class="w-full px-4 py-2 bg-blue-600 hover:bg-blue-700 rounded text-sm font-medium disabled:opacity-50">
          Log in
        </button>
      </form>

      <button
        v-if="withAccounts"
        type="button"
        class="block mx-auto text-xs text-gray-500 hover:text-white"
        data-testid="switch-login"
        @click="useToken = !useToken; failure = null"
      >
        {{ useToken ? 'Use a username and password' : 'Use the admin token' }}
      </button>
    </div>
  </div>
</template>
