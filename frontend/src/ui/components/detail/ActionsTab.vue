<script setup lang="ts">
import * as heroicons from '@heroicons/vue/24/outline'
import type { Component } from 'vue'
import { onMounted, ref } from 'vue'
import { heroiconName, type ActionColor, type ActionRun, type ServiceAction } from '../../../domain/action'
import { formatDateTime } from '../../../domain/format'
import { useGateways } from '../../gateways'
import { useNotificationStore } from '../../stores/notifications'

const props = defineProps<{ service: string; actions: ServiceAction[] }>()

const gateway = useGateways().actions
const notifications = useNotificationStore()
const runs = ref<ActionRun[]>([])
const running = ref('')
/** The action waiting for a yes. */
const confirming = ref<ServiceAction | null>(null)
const lastRun = ref<ActionRun | null>(null)

const colors: Record<ActionColor, string> = {
  blue: 'bg-blue-600 hover:bg-blue-700',
  green: 'bg-green-600 hover:bg-green-700',
  red: 'bg-red-600 hover:bg-red-700',
  yellow: 'bg-yellow-600 hover:bg-yellow-700',
  orange: 'bg-orange-600 hover:bg-orange-700',
  indigo: 'bg-indigo-600 hover:bg-indigo-700',
  purple: 'bg-purple-600 hover:bg-purple-700',
  pink: 'bg-pink-600 hover:bg-pink-700',
  gray: 'bg-gray-600 hover:bg-gray-700',
}

const icons = heroicons as unknown as Record<string, Component>
const iconOf = (action: ServiceAction): Component =>
  (action.icon && icons[heroiconName(action.icon)]) || heroicons.PlayIcon

async function loadRuns() {
  try {
    runs.value = await gateway.runs(props.service)
  } catch (error) {
    console.error(error)
  }
}

onMounted(loadRuns)

function ask(action: ServiceAction) {
  if (action.confirm) confirming.value = action
  else void run(action)
}

async function run(action: ServiceAction) {
  confirming.value = null
  running.value = action.name
  try {
    lastRun.value = await gateway.run(props.service, action.name)
    await loadRuns()
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error)
    notifications.error(`Failed to run ${action.name}: ${reason}`)
  } finally {
    running.value = ''
  }
}
</script>

<template>
  <div>
    <div class="flex flex-wrap gap-3 mb-6">
      <button
        v-for="action in actions"
        :key="action.name"
        data-testid="action"
        :title="action.description ?? action.name"
        :disabled="running !== ''"
        class="inline-flex items-center gap-2 px-4 py-2 rounded text-white text-sm transition disabled:opacity-50"
        :class="colors[action.color]"
        @click="ask(action)"
      >
        <component :is="iconOf(action)" class="h-5 w-5" />
        <span>{{ running === action.name ? 'Running...' : action.name }}</span>
      </button>
    </div>

    <div v-if="lastRun" class="mb-6" data-testid="last-run">
      <p class="text-sm mb-2" :class="lastRun.outcome === 'succeeded' ? 'text-green-300' : 'text-red-300'">
        {{ lastRun.action }} {{ lastRun.outcome }}
      </p>
      <pre class="bg-gray-900 rounded p-3 text-xs text-gray-300 overflow-x-auto whitespace-pre-wrap">{{ lastRun.output || '(no output)' }}</pre>
    </div>

    <h3 class="text-sm font-medium text-gray-400 uppercase tracking-wider mb-2">Recent runs</h3>
    <p v-if="runs.length === 0" class="text-gray-500 text-sm">No runs yet.</p>
    <ul v-else class="divide-y divide-gray-700">
      <li v-for="(r, index) in runs" :key="index" data-testid="run" class="py-2 text-sm">
        <details>
          <summary class="cursor-pointer flex gap-3 items-center">
            <span data-testid="outcome" :class="r.outcome === 'succeeded' ? 'text-green-300' : 'text-red-300'">{{ r.outcome }}</span>
            <span class="text-white">{{ r.action }}</span>
            <span class="text-gray-400">{{ formatDateTime(r.startedAt, 'short', 'Unknown') }}</span>
          </summary>
          <pre class="bg-gray-900 rounded p-3 mt-2 text-xs text-gray-300 overflow-x-auto whitespace-pre-wrap">{{ r.output || '(no output)' }}</pre>
        </details>
      </li>
    </ul>

    <!-- Confirmation modal -->
    <div v-if="confirming" class="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
      <div class="bg-gray-800 rounded-lg p-6 max-w-md w-full mx-4 border border-gray-700">
        <h3 class="text-lg font-semibold text-white mb-4">Run {{ confirming.name }}?</h3>
        <p v-if="confirming.description" class="text-gray-300 mb-6">{{ confirming.description }}</p>
        <div class="flex justify-end space-x-3">
          <button class="px-4 py-2 text-gray-400 hover:text-white transition" @click="confirming = null">Cancel</button>
          <button class="px-4 py-2 text-white rounded transition" :class="colors[confirming.color]" @click="run(confirming)">Run</button>
        </div>
      </div>
    </div>
  </div>
</template>
