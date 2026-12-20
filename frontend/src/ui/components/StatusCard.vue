<script setup lang="ts">
import { computed } from 'vue'
import { formatDateTime } from '../../domain/format'
import { ref } from 'vue'
import { useAuthStore } from '../stores/auth'
import { useStatusStore } from '../stores/status'
import SyncPreviewModal from './SyncPreviewModal.vue'

const store = useStatusStore()
const auth = useAuthStore()
const showPreview = ref(false)
const statusColor = computed(() => (store.system.isRunning ? 'bg-green-500' : 'bg-gray-500'))
const formattedDate = computed(() => formatDateTime(store.system.lastSync, 'long', 'Never'))
</script>

<template>
  <div class="bg-gray-800 p-4 rounded-lg shadow border border-gray-700 flex flex-col md:flex-row items-start md:items-center gap-4 md:space-x-6 md:gap-0">
    <!-- Status Indicator -->
    <div class="flex items-center space-x-2 w-full md:w-auto">
      <div :class="`w-3 h-3 rounded-full ${statusColor}`"></div>
      <span class="font-medium text-gray-200">System Status</span>
      <span v-if="store.system.version" class="text-xs text-gray-500 font-mono" data-testid="agent-version">v{{ store.system.version }}</span>
    </div>

    <!-- Last Sync Info -->
    <div class="flex flex-col w-full md:w-auto">
      <span class="text-xs text-gray-500 uppercase tracking-wider font-semibold">Last Sync</span>
      <span class="text-sm text-gray-300">{{ formattedDate }}</span>
    </div>

    <!-- Commit Info -->
    <div class="flex flex-col w-full md:w-auto md:max-w-xs" v-if="store.system.lastCommitHash">
      <span class="text-xs text-gray-500 uppercase tracking-wider font-semibold">Current Commit</span>
      <span class="text-sm text-gray-200 truncate" :title="store.system.lastCommitMessage || ''">
        {{ store.system.lastCommitMessage || 'No message' }}
      </span>
      <span class="text-xs text-gray-600 font-mono">
        {{ store.system.lastCommitHash.substring(0, 7) }}
      </span>
    </div>

    <!-- Action Button -->
    <div v-if="auth.can('operator')" class="w-full md:w-auto md:ml-auto flex gap-2">
      <button
        @click="showPreview = true"
        class="flex-1 md:flex-none px-4 py-2 bg-gray-700 hover:bg-gray-600 rounded text-sm font-medium transition"
        title="Show what the next sync would deploy, without deploying"
      >
        Preview
      </button>
      <button 
        @click="store.triggerSync()" 
        :disabled="store.syncing"
        class="flex-1 md:flex-none px-4 py-2 bg-blue-600 hover:bg-blue-700 rounded text-sm font-medium transition disabled:opacity-50 disabled:cursor-not-allowed"
      >
        {{ store.syncing ? 'Syncing...' : 'Force Sync' }}
      </button>
    </div>
    <SyncPreviewModal :isOpen="showPreview" @close="showPreview = false" />
  </div>
</template>
