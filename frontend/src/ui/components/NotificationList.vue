<script setup lang="ts">
import { useNotificationStore } from '../stores/notifications'

const notifications = useNotificationStore()
</script>

<template>
  <div class="fixed bottom-4 right-4 z-[60] space-y-2" aria-live="polite">
    <div
      v-for="message in notifications.messages"
      :key="message.id"
      role="alert"
      class="flex items-center gap-4 rounded border border-red-500/50 bg-gray-800 px-4 py-3 text-sm text-red-300 shadow-lg"
    >
      <span>{{ message.text }}</span>
      <button class="text-gray-400 hover:text-white" aria-label="Dismiss" @click="notifications.dismiss(message.id)">
        &times;
      </button>
    </div>
  </div>
</template>
