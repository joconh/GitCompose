<script setup lang="ts">
import { ref } from 'vue'
import type { Container, ContainerAction } from '../../../domain/container'
import { useGateways } from '../../gateways'
import { containerHealthClass, containerStateClass } from '../../statusStyles'
import { useAuthStore } from '../../stores/auth'
import { useNotificationStore } from '../../stores/notifications'
import ContainerStats from '../ContainerStats.vue'

defineProps<{ containers: Container[] }>()
const emit = defineEmits<{ changed: [] }>()

const { containers: control } = useGateways()
const auth = useAuthStore()
const notifications = useNotificationStore()
const actionLoading = ref<Record<string, string>>({})

/** Docker needs a moment before the new state is visible. */
const SETTLE_MS = 2000

const perform = async (containerId: string, action: ContainerAction) => {
  if (actionLoading.value[containerId]) return
  actionLoading.value[containerId] = action
  try {
    await control.perform(containerId, action)
    setTimeout(() => {
      emit('changed')
      actionLoading.value[containerId] = ''
    }, SETTLE_MS)
  } catch (error) {
    console.error(error)
    notifications.error(`Failed to ${action} container`)
    actionLoading.value[containerId] = ''
  }
}
</script>

<template>
  <div>
    <div v-if="containers.length === 0" class="text-gray-500 text-center py-10">
      No containers found for this stack.
    </div>
    <div v-else class="overflow-x-auto">
      <table class="min-w-full divide-y divide-gray-700 text-left">
        <thead>
          <tr>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Name</th>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Status</th>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Uptime</th>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Stats</th>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Image</th>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Ports</th>
            <th v-if="auth.can('operator')" class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider text-right">Actions</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-gray-700">
          <tr v-for="c in containers" :key="c.id">
            <td class="px-3 py-4 text-sm text-white font-mono">{{ c.name }}</td>
            <td class="px-3 py-4 text-sm">
              <span :class="containerStateClass(c.status, c.state)">
                {{ c.state }}
              </span>
              <span 
                v-if="c.status !== 'running'"
                :class="['text-xs ml-2', containerHealthClass(c.status)]"
              >
                ({{ c.status }})
              </span>
            </td>
            <td class="px-3 py-4 text-sm text-gray-300">{{ c.uptime }}</td>
            <td class="px-3 py-4 text-sm w-32">
              <ContainerStats :containerId="c.id" :running="c.state === 'running'" />
            </td>
            <td class="px-3 py-4 text-sm text-gray-300 truncate max-w-xs" :title="c.image">{{ c.image }}</td>
            <td class="px-3 py-4 text-sm text-gray-400 font-mono">{{ c.ports || '-' }}</td>
            <td v-if="auth.can('operator')" class="px-3 py-4 text-sm text-right space-x-2">
              <button 
                @click="perform(c.id, 'start')"
                v-if="c.state !== 'running'"
                :disabled="!!actionLoading[c.id]"
                class="text-green-400 hover:text-green-300 disabled:opacity-50"
                title="Start"
              >
                <svg xmlns="http://www.w3.org/2000/svg" class="h-5 w-5" viewBox="0 0 20 20" fill="currentColor">
                  <path fill-rule="evenodd" d="M10 18a8 8 0 100-16 8 8 0 000 16zM9.555 7.168A1 1 0 008 8v4a1 1 0 001.555.832l3-2a1 1 0 000-1.664l-3-2z" clip-rule="evenodd" />
                </svg>
              </button>
              <button 
                @click="perform(c.id, 'stop')"
                v-if="c.state === 'running'"
                :disabled="!!actionLoading[c.id]"
                class="text-red-400 hover:text-red-300 disabled:opacity-50"
                title="Stop"
              >
                <svg xmlns="http://www.w3.org/2000/svg" class="h-5 w-5" viewBox="0 0 20 20" fill="currentColor">
                  <path fill-rule="evenodd" d="M10 18a8 8 0 100-16 8 8 0 000 16zM8 7a1 1 0 00-1 1v4a1 1 0 001 1h4a1 1 0 001-1V8a1 1 0 00-1-1H8z" clip-rule="evenodd" />
                </svg>
              </button>
              <button 
                @click="perform(c.id, 'restart')"
                :disabled="!!actionLoading[c.id]"
                class="text-blue-400 hover:text-blue-300 disabled:opacity-50"
                title="Restart"
              >
                <svg xmlns="http://www.w3.org/2000/svg" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15" />
                </svg>
              </button>
              <span v-if="actionLoading[c.id]" class="text-xs text-blue-400 animate-pulse">
                {{ actionLoading[c.id] }}...
              </span>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>
