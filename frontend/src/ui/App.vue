<script setup lang="ts">
import { onMounted } from 'vue'
import { RouterView } from 'vue-router'
import LoginForm from './components/LoginForm.vue'
import NotificationList from './components/NotificationList.vue'
import { usePolling } from './composables/usePolling'
import { useAuthStore } from './stores/auth'
import { useStatusStore } from './stores/status'

const statusStore = useStatusStore()
const auth = useAuthStore()
onMounted(async () => {
  await auth.check()
  if (auth.state === 'in') {
    statusStore.fetchSyncStates()
    statusStore.fetchImageUpdates()
  }
})
// The server asks the registries rarely; this only picks up its answer.
usePolling(() => {
  if (auth.state === 'in') statusStore.fetchImageUpdates()
}, 10 * 60 * 1000)
usePolling(() => {
  if (auth.state !== 'in') return
  statusStore.fetchStatus()
  statusStore.fetchSyncStates()
}, 5000)
</script>

<template>
  <div class="min-h-screen bg-gray-900 text-gray-100 p-8">
    <div class="max-w-7xl mx-auto">
      <LoginForm v-if="auth.state === 'out'" />
      <template v-else-if="auth.state === 'in'">
        <div class="flex justify-end mb-2">
          <button class="text-xs text-gray-500 hover:text-white" @click="auth.logout">Log out</button>
        </div>
        <div
          v-if="statusStore.unreachableSince"
          role="status"
          class="mb-4 rounded border border-yellow-500/50 bg-yellow-900/20 px-4 py-2 text-sm text-yellow-300"
        >
          The agent is not answering. What you see is from
          {{ statusStore.unreachableSince.toLocaleTimeString() }} or earlier.
        </div>
        <RouterView />
      </template>
    </div>
    <NotificationList />
  </div>
</template>

<style>
body {
  margin: 0;
  font-family: 'Inter', sans-serif;
}
</style>
