<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { shortCommit } from '../../../domain/deploy'
import { withContext, type ComposeDiff, type DiffChange } from '../../../domain/diff'
import { useGateways } from '../../gateways'

const props = defineProps<{ service: string }>()

const { inspector } = useGateways()
const diff = ref<ComposeDiff | null>(null)
const loading = ref(true)
const failed = ref(false)
const full = ref(false)

const shown = computed(() => {
  if (!diff.value) return []
  return full.value ? diff.value.lines : withContext(diff.value.lines)
})

const rowClass: Record<DiffChange, string> = {
  same: 'text-gray-400',
  added: 'bg-green-900/30 text-green-300',
  removed: 'bg-red-900/30 text-red-300',
}
const mark: Record<DiffChange, string> = { same: ' ', added: '+', removed: '-' }

onMounted(async () => {
  try {
    diff.value = await inspector.getDiff(props.service)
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
    <p v-else-if="failed" class="text-red-400 text-center py-10">Could not load the diff.</p>
    <div v-else-if="diff && diff.deployedCommit === null" class="text-gray-500 text-center py-10">
      <p>Not deployed by this agent yet.</p>
      <p class="text-sm mt-2">There is nothing to compare with until the first deploy.</p>
    </div>
    <div v-else-if="diff && !diff.hasChanges" class="text-gray-500 text-center py-10" data-testid="no-changes">
      <p>The compose file matches the last deploy.</p>
    </div>
    <div v-else-if="diff">
      <div class="flex items-center justify-between mb-3 text-sm text-gray-400">
        <span>
          Git against the last deploy at
          <span class="font-mono" data-testid="commit">{{ shortCommit(diff.deployedCommit ?? '') }}</span>.
          Secrets appear as placeholders.
        </span>
        <button class="text-xs text-gray-500 hover:text-white" @click="full = !full">
          {{ full ? 'Show changes only' : 'Show the whole file' }}
        </button>
      </div>
      <pre class="bg-gray-900 rounded text-xs overflow-x-auto py-2"><template v-for="(line, i) in shown" :key="i"><span
        v-if="line === null" class="block px-3 text-gray-600" data-testid="gap">…
</span><span
        v-else :data-testid="line.change" :class="['block px-3', rowClass[line.change]]">{{ mark[line.change] }} {{ line.text }}
</span></template></pre>
    </div>
  </div>
</template>
