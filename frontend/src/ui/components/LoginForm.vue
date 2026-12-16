<script setup lang="ts">
import { ref } from 'vue'
import { useAuthStore } from '../stores/auth'

const auth = useAuthStore()
const token = ref('')
const failed = ref(false)
const busy = ref(false)

const submit = async () => {
  busy.value = true
  failed.value = false
  try {
    await auth.login(token.value)
  } catch (error) {
    console.error(error)
    failed.value = true
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="flex justify-center pt-24">
    <form class="w-full max-w-sm bg-gray-800 border border-gray-700 rounded-lg p-6 space-y-4" @submit.prevent="submit">
      <h1 class="text-2xl font-bold text-blue-400">Git-Compose</h1>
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
      <p v-if="failed" class="text-sm text-red-400" role="alert">Login failed. Check the token.</p>
      <button type="submit" :disabled="busy" class="w-full px-4 py-2 bg-blue-600 hover:bg-blue-700 rounded text-sm font-medium disabled:opacity-50">
        Log in
      </button>
    </form>
  </div>
</template>
