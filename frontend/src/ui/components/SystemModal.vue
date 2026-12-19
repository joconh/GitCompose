<script setup lang="ts">
import { nextTick, onUnmounted, ref, watch } from 'vue'
import { pruneAndMeasure } from '../../application/useCases'
import { formatBytes } from '../../domain/format'
import type { DiskUsage, PruneReport } from '../../domain/system'
import { useGateways } from '../gateways'
import { useNotificationStore } from '../stores/notifications'

const props = defineProps<{ isOpen: boolean }>()
const emit = defineEmits<{ close: [] }>()

const { system } = useGateways()
const notifications = useNotificationStore()
const loading = ref(false)
const pruning = ref(false)
const usage = ref<DiskUsage | null>(null)
const report = ref<PruneReport | null>(null)
const showConfirm = ref(false)
const includeVolumes = ref(false)
const dialog = ref<HTMLElement | null>(null)

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'
let opener: HTMLElement | null = null

/** Keeps Tab and Shift+Tab inside the dialog. */
const trapTab = (event: KeyboardEvent) => {
  const inside = Array.from(dialog.value?.querySelectorAll<HTMLElement>(FOCUSABLE) ?? [])
  if (!dialog.value || inside.length === 0) {
    event.preventDefault()
    dialog.value?.focus()
    return
  }
  const first = inside[0]
  const last = inside[inside.length - 1]
  const active = document.activeElement
  if (event.shiftKey && (active === first || active === dialog.value || !dialog.value.contains(active))) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && (active === last || !dialog.value.contains(active))) {
    event.preventDefault()
    first.focus()
  }
}

const onKey = (event: KeyboardEvent) => {
  if (event.key === 'Tab') return trapTab(event)
  if (event.key !== 'Escape') return
  // Escape backs out of the confirmation first.
  if (showConfirm.value) showConfirm.value = false
  else emit('close')
}
onUnmounted(() => window.removeEventListener('keydown', onKey))

const fetchUsage = async () => {
  loading.value = true
  try {
    usage.value = await system.getDiskUsage()
  } catch (error) {
    console.error(error)
    usage.value = null
  } finally {
    loading.value = false
  }
}

const confirmPrune = () => {
  includeVolumes.value = false
  showConfirm.value = true
}

const handlePrune = async () => {
  showConfirm.value = false
  pruning.value = true
  try {
    const result = await pruneAndMeasure(system, includeVolumes.value)
    report.value = result.report
    usage.value = result.usage
  } catch (error) {
    console.error(error)
    notifications.error('Prune failed')
  } finally {
    pruning.value = false
  }
}

watch(() => props.isOpen, async (isOpen) => {
  if (!isOpen) {
    window.removeEventListener('keydown', onKey)
    // Back to what opened the dialog.
    opener?.focus()
    opener = null
    return
  }
  opener = document.activeElement instanceof HTMLElement ? document.activeElement : null
  window.addEventListener('keydown', onKey)
  await nextTick()
  dialog.value?.focus()
  report.value = null
  showConfirm.value = false
  fetchUsage()
})
</script>

<template>
  <div v-if="isOpen" class="fixed inset-0 bg-black/70 flex items-center justify-center z-50 p-4">
    <div
      ref="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="system-modal-title"
      tabindex="-1"
      class="bg-gray-800 rounded-lg shadow-xl border border-gray-700 w-full max-w-2xl max-h-[90vh] overflow-y-auto relative focus:outline-none"
    >
      
      <!-- Header -->
      <div class="flex justify-between items-center p-6 border-b border-gray-700 bg-gray-800 sticky top-0 z-10">
        <h2 id="system-modal-title" class="text-xl font-bold text-white flex items-center">
          <svg class="w-6 h-6 mr-2 text-yellow-500" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path>
          </svg>
          System Maintenance
        </h2>
        <button @click="$emit('close')" aria-label="Dismiss" class="text-gray-400 hover:text-white">
          <svg class="w-6 h-6" aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path>
          </svg>
        </button>
      </div>

      <!-- Content -->
      <div class="p-6 space-y-8">
        
        <!-- Disk Usage -->
        <div>
          <h3 class="text-sm uppercase text-gray-400 font-bold mb-3 tracking-wider">Disk Usage</h3>
          <div v-if="loading" class="animate-pulse space-y-3">
             <div class="h-10 bg-gray-700 rounded"></div>
             <div class="h-10 bg-gray-700 rounded"></div>
          </div>
          <div v-else-if="usage" class="grid grid-cols-1 md:grid-cols-3 gap-4">
            <div class="bg-gray-700/50 p-4 rounded border border-gray-600">
              <span class="text-xs text-gray-400 block mb-1">Images</span>
              <div class="text-2xl font-mono text-white">{{ formatBytes(usage.images.bytes) }}</div>
              <div class="text-xs text-gray-500 mt-1">{{ usage.images.count }} images</div>
            </div>
            <div class="bg-gray-700/50 p-4 rounded border border-gray-600">
              <span class="text-xs text-gray-400 block mb-1">Containers</span>
              <div class="text-2xl font-mono text-white">{{ formatBytes(usage.containers.bytes) }}</div>
              <div class="text-xs text-gray-500 mt-1">{{ usage.containers.count }} containers</div>
            </div>
            <div class="bg-gray-700/50 p-4 rounded border border-gray-600">
              <span class="text-xs text-gray-400 block mb-1">Volumes</span>
              <div class="text-2xl font-mono text-white">{{ formatBytes(usage.volumes.bytes) }}</div>
              <div class="text-xs text-gray-500 mt-1">{{ usage.volumes.count }} volumes</div>
            </div>
          </div>
        </div>

        <!-- Prune Action -->
        <div class="bg-red-900/20 border border-red-900/50 rounded-lg p-4">
          <div class="flex justify-between items-start">
            <div>
              <h3 class="text-red-400 font-bold mb-1">Clean Up System</h3>
              <div class="text-sm text-gray-400 max-w-md">
                This will remove:
                <ul class="list-disc list-inside mt-1 ml-2 text-gray-500">
                  <li>All stopped containers</li>
                  <li>All unused networks</li>
                  <li>All unused images (dangling + unreferenced)</li>
                  <li>Build cache</li>
                </ul>
                <p class="mt-1">Volumes are kept unless you choose otherwise when confirming.</p>
              </div>
            </div>
            <button 
              @click="confirmPrune"
              :disabled="pruning"
              class="px-4 py-2 bg-red-600 hover:bg-red-700 text-white font-medium rounded shadow-lg transition disabled:opacity-50 disabled:cursor-not-allowed flex items-center"
            >
              <svg v-if="pruning" class="animate-spin h-4 w-4 mr-2" fill="none" viewBox="0 0 24 24">
                <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4"></circle>
                <path class="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z"></path>
              </svg>
              {{ pruning ? 'Cleaning...' : 'Prune Now' }}
            </button>
          </div>
        </div>

        <!-- Result -->
        <div v-if="report" class="bg-green-900/20 border border-green-900/50 rounded p-4 animate-fade-in">
          <h4 class="text-green-400 font-bold mb-2 flex items-center">
            <svg class="w-5 h-5 mr-2" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"></path>
            </svg>
            Cleaned Successfully!
          </h4>
          <p class="text-gray-300">
            Reclaimed Space: <span class="font-bold text-white">{{ formatBytes(report.reclaimedBytes) }}</span>
          </p>
          
          <details class="mt-2">
            <summary class="text-xs text-gray-500 cursor-pointer hover:text-gray-400">View Details</summary>
            <pre class="mt-2 text-xs text-gray-400 bg-gray-900 p-2 rounded overflow-x-auto max-h-40">
Deleted Images: {{ report.deletedImages }}
Deleted Containers: {{ report.deletedContainers }}
Deleted Networks: {{ report.deletedNetworks }}
Deleted Volumes: {{ report.deletedVolumes }}
Deleted Build Cache: {{ formatBytes(report.buildCacheBytes) }}
            </pre>
          </details>
        </div>

      </div>
      
      <!-- Footer -->
      <div class="p-4 bg-gray-800 border-t border-gray-700 text-right">
        <button @click="$emit('close')" class="text-gray-400 hover:text-white text-sm">Close</button>
      </div>

      <!-- Confirmation Overlay -->
      <div v-if="showConfirm" class="absolute inset-0 bg-gray-900/90 flex items-center justify-center z-20 rounded-lg p-6">
        <div class="bg-gray-800 border border-red-500/50 p-6 rounded-lg max-w-sm w-full shadow-2xl transform scale-100 transition-all">
          <h3 class="text-lg font-bold text-white mb-2">Are you absolutely sure?</h3>
          <p class="text-gray-400 text-sm mb-6">
            This action is destructive and cannot be undone. All unused images and stopped containers will be deleted.
          </p>
          <label class="flex items-start gap-2 text-sm text-red-300 mb-6">
            <input v-model="includeVolumes" type="checkbox" class="mt-1">
            <span>Also delete unused volumes. The data in them is lost.</span>
          </label>
          <div class="flex justify-end space-x-3">
            <button 
              @click="showConfirm = false"
              class="px-4 py-2 text-gray-300 hover:text-white font-medium"
            >
              Cancel
            </button>
            <button 
              @click="handlePrune"
              class="px-4 py-2 bg-red-600 hover:bg-red-700 text-white font-bold rounded shadow-lg"
            >
              Yes, Prune
            </button>
          </div>
        </div>
      </div>

    </div>
  </div>
</template>
