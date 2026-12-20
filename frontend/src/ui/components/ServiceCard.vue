<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { formatDateTime } from '../../domain/format'
import type { Service } from '../../domain/service'
import { shortCommit } from '../../domain/deploy'
import { syncLabel } from '../../domain/sync'
import { badgeClass, cardClass, syncClass } from '../statusStyles'
import { useAuthStore } from '../stores/auth'
import { useStatusStore } from '../stores/status'

const props = defineProps<{ service: Service }>()

const store = useStatusStore()
const auth = useAuthStore()
const router = useRouter()
const isDeploying = ref(false)

const statusClass = computed(() =>
  isDeploying.value ? 'border-blue-500/50 animate-pulse' : cardClass(props.service.status))
const sync = computed(() => store.syncStates[props.service.name]?.state)
const pausedAt = computed(() => store.syncStates[props.service.name]?.pausedAt ?? null)
const secretsChanged = computed(() => store.syncStates[props.service.name]?.secretsChanged ?? false)
const newImages = computed(() => store.imageUpdates[props.service.name] ?? [])
const isManual = computed(() => store.syncStates[props.service.name]?.policy === 'manual')
const lastDeployed = computed(() => formatDateTime(props.service.lastUpdated, 'short', 'Unknown'))

const handleDeploy = async () => {
  if (isDeploying.value) return
  isDeploying.value = true
  try {
    await store.deploy(props.service.name)
  } finally {
    isDeploying.value = false
  }
}

const goToDetail = () => router.push(`/service/${props.service.name}`)
</script>

<template>
  <div 
    @click="goToDetail"
    :class="`bg-gray-800 p-5 rounded-lg border border-l-4 shadow-sm hover:shadow-md transition cursor-pointer hover:bg-gray-750 ${statusClass}`"
  >
    <div class="flex justify-between items-start mb-3">
      <h3 class="text-lg font-bold text-gray-100">{{ service.name }}</h3>
      <span
        :class="['text-xs px-2 py-1 rounded uppercase font-semibold tracking-wide border', badgeClass(service.status)]"
      >
        {{ isDeploying ? 'DEPLOYING' : service.status }}
      </span>
    </div>
    
    <div v-if="sync" class="mb-3">
      <span
        data-testid="sync-state"
        :class="['text-xs px-2 py-0.5 rounded font-semibold border', syncClass(sync)]"
      >
        {{ syncLabel(sync) }}
      </span>
      <span
        v-if="pausedAt"
        data-testid="paused"
        title="Rolled back: nothing deploys it until you resume"
        class="ml-2 text-xs px-2 py-0.5 rounded border border-yellow-700 text-yellow-300"
      >
        Paused at {{ shortCommit(pausedAt) }}
      </span>
      <span
        v-if="secretsChanged"
        data-testid="secrets-changed"
        title="Nothing changed in Git, but the configuration differs: a secret in the vault, most likely"
        class="ml-2 text-xs px-2 py-0.5 rounded border border-yellow-700 text-yellow-300"
      >
        Secret changed
      </span>
      <span
        v-if="newImages.length"
        data-testid="image-update"
        :title="`Newer in the registry: ${newImages.join(', ')}`"
        class="ml-2 text-xs px-2 py-0.5 rounded border border-blue-700 text-blue-300"
      >
        Update available
      </span>
      <span
        v-if="isManual"
        data-testid="sync-policy"
        title="Changes in Git are not deployed until you deploy"
        class="ml-2 text-xs px-2 py-0.5 rounded border border-gray-600 text-gray-400"
      >
        Manual
      </span>
    </div>

    <div class="mb-4">
      <span class="text-xs text-gray-500 uppercase tracking-wider font-semibold block mb-1">
        Started At
      </span>
      <span class="text-sm text-gray-300 font-mono">
        {{ lastDeployed }}
      </span>
    </div>

    <div v-if="auth.can('operator')" class="flex justify-end pt-2 border-t border-gray-700/50">
      <button 
        @click.stop="handleDeploy"
        :disabled="isDeploying"
        class="px-4 py-2 bg-gray-700 hover:bg-gray-600 text-white text-sm font-medium rounded transition active:scale-95 disabled:opacity-50 disabled:cursor-not-allowed"
      >
        <span v-if="isDeploying" class="flex items-center space-x-2">
          <svg class="animate-spin h-4 w-4 text-white" xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24">
            <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4"></circle>
            <path class="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z"></path>
          </svg>
          <span>Deploying...</span>
        </span>
        <span v-else>Redeploy</span>
      </button>
    </div>
  </div>
</template>
