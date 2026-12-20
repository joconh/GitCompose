<script setup lang="ts">
import { ref, watch } from 'vue'
import { deploysOnSync, plannedLabel, type SyncPreview } from '../../domain/sync'
import { useDialog } from '../composables/useDialog'
import { useGateways } from '../gateways'

const props = defineProps<{ isOpen: boolean }>()
const emit = defineEmits<{ close: [] }>()

const { services } = useGateways()
const dialog = ref<HTMLElement | null>(null)
const loading = ref(false)
const failure = ref<string | null>(null)
const preview = ref<SyncPreview | null>(null)

const load = async () => {
  loading.value = true
  failure.value = null
  preview.value = null
  try {
    preview.value = await services.previewSync()
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error)
  } finally {
    loading.value = false
  }
}

useDialog(() => props.isOpen, dialog, () => emit('close'), () => void load())
watch(() => props.isOpen, (open) => { if (!open) preview.value = null })

const short = (hash: string) => hash.substring(0, 7)
</script>

<template>
  <div v-if="isOpen" class="fixed inset-0 bg-black/70 flex items-center justify-center z-50 p-4">
    <div
      ref="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="sync-preview-title"
      tabindex="-1"
      class="bg-gray-800 rounded-lg shadow-xl border border-gray-700 w-full max-w-2xl max-h-[90vh] overflow-y-auto focus:outline-none"
    >
      <div class="flex justify-between items-center p-6 border-b border-gray-700">
        <h2 id="sync-preview-title" class="text-xl font-bold text-white">Preview of the next sync</h2>
        <button @click="emit('close')" aria-label="Dismiss" class="text-gray-400 hover:text-white">
          <svg class="w-6 h-6" aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path>
          </svg>
        </button>
      </div>

      <div class="p-6 space-y-4" aria-live="polite">
        <p v-if="loading" class="text-gray-400">Fetching from Git...</p>
        <p v-else-if="failure" role="alert" class="text-red-400" data-testid="preview-error">{{ failure }}</p>
        <template v-else-if="preview">
          <p v-if="preview.upToDate" class="text-gray-300" data-testid="preview-empty">Git has nothing new. A sync would change nothing.</p>
          <template v-else>
            <p class="text-sm text-gray-400">
              Moves from <span class="font-mono text-gray-200">{{ short(preview.from?.hash ?? '') }}</span>
              to <span class="font-mono text-gray-200">{{ short(preview.to?.hash ?? '') }}</span>
              <span v-if="preview.to?.message"> ({{ preview.to.message }})</span>.
              Nothing has been deployed or changed.
            </p>
            <p v-if="preview.rewritten" role="alert" class="text-yellow-400 text-sm" data-testid="preview-rewritten">
              The upstream history was rewritten. A sync would reset the clone to it.
            </p>
            <p v-if="preview.services.length === 0" class="text-gray-300">No service is affected.</p>
            <ul v-else class="space-y-3">
              <li v-for="s in preview.services" :key="s.name" class="bg-gray-700/50 border border-gray-600 rounded p-3" data-testid="preview-service">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="font-medium text-white">{{ s.name }}</span>
                  <span :class="deploysOnSync(s.action) ? 'text-green-400' : 'text-yellow-400'" class="text-xs font-semibold">{{ plannedLabel(s.action) }}</span>
                </div>
                <ul v-if="s.files.length" class="mt-2 text-xs font-mono text-gray-400 space-y-0.5">
                  <li v-for="f in s.files" :key="f">{{ f }}</li>
                </ul>
              </li>
            </ul>
          </template>
        </template>
      </div>

      <div class="p-6 border-t border-gray-700 flex justify-end">
        <button @click="emit('close')" class="px-4 py-2 bg-gray-700 hover:bg-gray-600 text-white rounded">Close</button>
      </div>
    </div>
  </div>
</template>
