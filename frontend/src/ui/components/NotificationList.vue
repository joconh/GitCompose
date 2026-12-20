<script setup lang="ts">
import { useNotificationStore } from '../stores/notifications'

const notifications = useNotificationStore()
</script>

<template>
  <div class="fixed bottom-4 right-4 z-[60] space-y-2" aria-live="polite">
    <div
      v-for="message in notifications.messages"
      :key="message.id"
      :role="message.kind === 'error' ? 'alert' : 'status'"
      :class="message.kind === 'error' ? 'border-red-500/50 text-red-300' : 'border-green-500/50 text-green-300'"
      class="flex items-center gap-4 rounded border bg-gray-800 px-4 py-3 text-sm shadow-lg"
    >
      <span>{{ message.text }}</span>
      <button class="text-gray-400 hover:text-white" aria-label="Dismiss" @click="notifications.dismiss(message.id)">
        &times;
      </button>
    </div>
  </div>
</template>
