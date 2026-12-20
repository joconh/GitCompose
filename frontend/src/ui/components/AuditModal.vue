<script setup lang="ts">
import { ref } from 'vue'
import type { AuditEntry } from '../../domain/account'
import { formatDateTime } from '../../domain/format'
import { useDialog } from '../composables/useDialog'
import { useGateways } from '../gateways'

const props = defineProps<{ isOpen: boolean }>()
const emit = defineEmits<{ close: [] }>()

const { accounts } = useGateways()
const dialog = ref<HTMLElement | null>(null)
const entries = ref<AuditEntry[]>([])
const loading = ref(false)
const failure = ref<string | null>(null)

const load = async () => {
  loading.value = true
  failure.value = null
  try {
    entries.value = await accounts.audit()
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error)
  } finally {
    loading.value = false
  }
}

useDialog(() => props.isOpen, dialog, () => emit('close'), () => void load())
</script>

<template>
  <div v-if="isOpen" class="fixed inset-0 bg-black/70 flex items-center justify-center z-50 p-4">
    <div
      ref="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="audit-title"
      tabindex="-1"
      class="bg-gray-800 rounded-lg shadow-xl border border-gray-700 w-full max-w-5xl max-h-[90vh] overflow-y-auto focus:outline-none"
    >
      <div class="flex justify-between items-center p-6 border-b border-gray-700">
        <h2 id="audit-title" class="text-xl font-bold text-white">Audit log</h2>
        <button aria-label="Dismiss" class="text-gray-400 hover:text-white" @click="emit('close')">
          <svg class="w-6 h-6" aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path>
          </svg>
        </button>
      </div>
      <div class="p-6">
        <p class="text-xs text-gray-500 mb-3">Sign-ins and every change, the latest 500. Reading is not recorded.</p>
        <p v-if="loading" class="text-gray-400">Loading...</p>
        <p v-else-if="failure" role="alert" class="text-red-400">{{ failure }}</p>
        <p v-else-if="entries.length === 0" class="text-gray-400" data-testid="audit-empty">Nothing recorded yet.</p>
        <table v-else class="w-full text-sm">
          <thead class="text-left text-xs uppercase text-gray-500">
            <tr><th class="py-1 pr-3">When</th><th class="pr-3">Who</th><th class="pr-3">What</th><th class="pr-3">Where</th><th>Result</th></tr>
          </thead>
          <tbody class="divide-y divide-gray-700">
            <tr v-for="(e, i) in entries" :key="i" data-testid="audit-entry">
              <td class="py-1.5 pr-3 text-gray-400 whitespace-nowrap">{{ formatDateTime(e.at, 'short', '') }}</td>
              <td class="pr-3 text-white">{{ e.actor }}</td>
              <td class="pr-3 font-mono text-xs text-gray-300">{{ e.action }}</td>
              <td class="pr-3 font-mono text-xs text-gray-400">{{ e.target }}</td>
              <td :class="e.outcome === 'ok' ? 'text-green-400' : 'text-red-400'">{{ e.outcome === 'ok' ? 'ok' : 'refused or failed' }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>
  </div>
</template>
