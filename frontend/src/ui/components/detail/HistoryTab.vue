<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { formatDuration, shortCommit, type Deploy } from '../../../domain/deploy'
import { formatDateTime } from '../../../domain/format'
import { useGateways } from '../../gateways'
import { useAuthStore } from '../../stores/auth'
import { useStatusStore } from '../../stores/status'

const props = defineProps<{ service: string }>()

const { inspector } = useGateways()
const store = useStatusStore()
const auth = useAuthStore()
const deploys = ref<Deploy[]>([])
/** The deploy being rolled back to, once asked to confirm. */
const confirming = ref<string | null>(null)
const loading = ref(true)
const failed = ref(false)

const outcomeClass: Record<Deploy['outcome'], string> = {
  succeeded: 'text-green-300 bg-green-900/30 border-green-700/50',
  failed: 'text-red-300 bg-red-900/30 border-red-700/50',
  skipped: 'text-gray-400 bg-gray-700/50 border-gray-600/50',
}

async function load() {
  try {
    deploys.value = await inspector.listDeploys(props.service)
    failed.value = false
  } catch (error) {
    console.error(error)
    failed.value = true
  } finally {
    loading.value = false
  }
}

onMounted(load)

/** What runs now is the newest success; only earlier ones can be rolled back to. */
const rollbackTargets = computed(() => {
  const succeeded = deploys.value.filter((d) => d.outcome === 'succeeded')
  const current = succeeded[0]?.commit
  return new Set(succeeded.filter((d) => d.commit !== current).map((d) => d.startedAt))
})

async function rollBack(deploy: Deploy) {
  confirming.value = null
  if (await store.rollback(props.service, deploy.commit)) await load()
}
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
          <span v-if="auth.can('operator') && rollbackTargets.has(deploy.startedAt)" class="ml-auto">
            <button
              v-if="confirming !== deploy.startedAt"
              data-testid="rollback"
              class="text-xs text-gray-400 hover:text-white underline"
              @click="confirming = deploy.startedAt"
            >Roll back</button>
            <span v-else class="text-xs">
              <span class="text-yellow-300">Deploy this and pause the service?</span>
              <button data-testid="rollback-confirm" class="ml-2 text-yellow-300 hover:text-white underline"
                @click="rollBack(deploy)">Confirm</button>
              <button data-testid="rollback-cancel" class="ml-2 text-gray-400 hover:text-white underline"
                @click="confirming = null">Cancel</button>
            </span>
          </span>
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
