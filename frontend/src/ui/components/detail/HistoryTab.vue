<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { formatDuration, shortCommit, type Deploy } from '../../../domain/deploy'
import { formatDateTime } from '../../../domain/format'
import { useGateways } from '../../gateways'

const props = defineProps<{ service: string }>()

const { inspector } = useGateways()
const deploys = ref<Deploy[]>([])
const loading = ref(true)
const failed = ref(false)

const outcomeClass: Record<Deploy['outcome'], string> = {
  succeeded: 'text-green-300 bg-green-900/30 border-green-700/50',
  failed: 'text-red-300 bg-red-900/30 border-red-700/50',
  skipped: 'text-gray-400 bg-gray-700/50 border-gray-600/50',
}

onMounted(async () => {
  try {
    deploys.value = await inspector.listDeploys(props.service)
  } catch (error) {
    console.error(error)
    failed.value = true
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div>
    <div v-if="loading" class="animate-pulse space-y-3">
      <div class="h-6 bg-gray-700/50 rounded w-full"></div>
      <div class="h-6 bg-gray-700/50 rounded w-3/4"></div>
    </div>
    <p v-else-if="failed" class="text-red-400 text-center py-10">Could not load the history.</p>
    <div v-else-if="deploys.length === 0" class="text-gray-500 text-center py-10">
      <p>No deploys yet.</p>
      <p class="text-sm mt-2">Every deploy of this service is recorded here.</p>
    </div>
    <ul v-else class="divide-y divide-gray-700">
      <li v-for="deploy in deploys" :key="deploy.startedAt + deploy.trigger" data-testid="deploy" class="py-3">
        <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
          <span
            data-testid="outcome"
            :class="['px-2 py-0.5 rounded border text-xs uppercase font-semibold', outcomeClass[deploy.outcome]]"
          >{{ deploy.outcome }}</span>
          <span class="text-gray-300">{{ formatDateTime(deploy.startedAt, 'short', 'Unknown') }}</span>
          <span class="text-gray-500">{{ formatDuration(deploy.startedAt, deploy.finishedAt) }}</span>
          <span class="text-gray-400">{{ deploy.trigger }}</span>
          <span class="font-mono text-gray-400" :title="deploy.commit">{{ shortCommit(deploy.commit) }}</span>
        </div>
        <details v-if="deploy.output" class="mt-2">
          <summary class="text-xs text-gray-500 cursor-pointer hover:text-gray-300">Output</summary>
          <pre
            data-testid="output"
            class="mt-2 p-3 bg-gray-900 rounded text-xs text-gray-300 overflow-x-auto whitespace-pre-wrap"
          >{{ deploy.output }}</pre>
        </details>
      </li>
    </ul>
  </div>
</template>
