<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import type { ServiceAction } from '../../domain/action'
import type { Container } from '../../domain/container'
import { detailTabs, type TabId } from '../../domain/tabs'
import ActionsTab from '../components/detail/ActionsTab.vue'
import BackupsTab from '../components/detail/BackupsTab.vue'
import ContainersTab from '../components/detail/ContainersTab.vue'
import DiffTab from '../components/detail/DiffTab.vue'
import FilesTab from '../components/detail/FilesTab.vue'
import HistoryTab from '../components/detail/HistoryTab.vue'
import LogsTab from '../components/detail/LogsTab.vue'
import SecretsTab from '../components/detail/SecretsTab.vue'
import { usePolling } from '../composables/usePolling'
import { useGateways } from '../gateways'
import { shortCommit } from '../../domain/deploy'
import { syncLabel } from '../../domain/sync'
import { badgeClass, syncClass } from '../statusStyles'
import { useAuthStore } from '../stores/auth'
import { useStatusStore } from '../stores/status'

const route = useRoute()
const router = useRouter()
const store = useStatusStore()
const auth = useAuthStore()
const { inspector, actions: actionGateway } = useGateways()

const serviceName = route.params.name as string
const activeTab = ref<TabId>('containers')
const containers = ref<Container[]>([])
const actions = ref<ServiceAction[]>([])
const selectedContainer = ref('')
const isDeploying = ref(false)

const service = computed(() => store.services.find((s) => s.name === serviceName))
const sync = computed(() => store.syncStates[serviceName]?.state)
const pausedAt = computed(() => store.syncStates[serviceName]?.pausedAt ?? null)
const secretsChanged = computed(() => store.syncStates[serviceName]?.secretsChanged ?? false)
const newImages = computed(() => store.imageUpdates[serviceName] ?? [])
const isManual = computed(() => store.syncStates[serviceName]?.policy === 'manual')
const tabs = computed(() => detailTabs(containers.value, actions.value.length > 0, auth.can('operator')))

const fetchContainers = async () => {
  try {
    containers.value = await inspector.listContainers(serviceName)
    selectedContainer.value ||= containers.value[0]?.id ?? ''
  } catch (error) {
    console.error(error)
  }
}

const fetchActions = async () => {
  try {
    actions.value = await actionGateway.list(serviceName)
  } catch (error) {
    // A broken actions.yml hides the tab; the Files tab shows the file.
    console.error(error)
  }
}

const handleRedeploy = async () => {
  if (isDeploying.value) return
  isDeploying.value = true
  try {
    await store.deploy(serviceName)
  } finally {
    isDeploying.value = false
  }
}

onMounted(() => {
  if (!service.value) store.fetchServices()
  store.fetchSyncStates()
  fetchContainers()
  if (auth.can('operator')) fetchActions()
})

usePolling(() => {
  fetchContainers()
  store.fetchServices()
}, 3000)
</script>

<template>
  <div>
    <!-- Breadcrumb / Header -->
    <div class="mb-6 flex flex-col md:flex-row md:items-center justify-between gap-4">
      <div class="flex items-center space-x-2 min-w-0 flex-1">
        <button @click="router.push('/')" class="text-gray-400 hover:text-white flex-shrink-0">
          &larr; Back
        </button>
        <span class="text-gray-600 flex-shrink-0">/</span>
        <h1 class="text-2xl font-bold text-white truncate min-w-0">{{ serviceName }}</h1>
        <span v-if="service" :class="`px-2 py-0.5 border rounded text-xs uppercase flex-shrink-0 whitespace-nowrap ${badgeClass(service.status)}`">
          {{ service.status === 'unhealthy' ? 'RUNNING (UNHEALTHY)' : service.status }}
        </span>
        <span
          v-if="sync"
          data-testid="sync-state"
          :class="`px-2 py-0.5 border rounded text-xs flex-shrink-0 whitespace-nowrap ${syncClass(sync)}`"
        >
          {{ syncLabel(sync) }}
        </span>
        <span
          v-if="pausedAt"
          data-testid="paused"
          title="Rolled back: nothing deploys it until you resume"
          class="px-2 py-0.5 border border-yellow-700 text-yellow-300 rounded text-xs flex-shrink-0 whitespace-nowrap"
        >
          Paused at {{ shortCommit(pausedAt) }}
        </span>
        <span
          v-if="secretsChanged"
          data-testid="secrets-changed"
          title="Nothing changed in Git, but the configuration differs: a secret in the vault, most likely"
          class="px-2 py-0.5 border border-yellow-700 text-yellow-300 rounded text-xs flex-shrink-0 whitespace-nowrap"
        >
          Secret changed
        </span>
        <span
          v-if="newImages.length"
          data-testid="image-update"
          :title="`Newer in the registry: ${newImages.join(', ')}`"
          class="px-2 py-0.5 border border-blue-700 text-blue-300 rounded text-xs flex-shrink-0 whitespace-nowrap"
        >
          Update available
        </span>
        <span
          v-if="isManual"
          data-testid="sync-policy"
          title="Changes in Git are not deployed until you deploy"
          class="px-2 py-0.5 border border-gray-600 text-gray-400 rounded text-xs flex-shrink-0 whitespace-nowrap"
        >
          Manual
        </span>
      </div>
      <div v-if="auth.can('operator')" class="flex items-center gap-2 flex-shrink-0 md:self-center self-end">
      <button
        v-if="pausedAt"
        @click="store.resume(serviceName)"
        title="Deploy what Git has now and let the agent manage the service again"
        class="text-sm font-medium px-4 py-2 bg-yellow-700 hover:bg-yellow-600 text-white rounded transition"
      >
        Resume
      </button>
      <button 
        @click="handleRedeploy" 
        :disabled="isDeploying"
        class="text-sm font-medium px-4 py-2 bg-gray-700 hover:bg-gray-600 text-white rounded transition flex items-center space-x-2 disabled:opacity-50 disabled:cursor-not-allowed"
      >
        <span v-if="isDeploying">
          <svg class="animate-spin h-4 w-4 text-white inline mr-1" xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24">
            <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4"></circle>
            <path class="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z"></path>
          </svg>
          Deploying...
        </span>
        <span v-else>Redeploy</span>
      </button>
      </div>
    </div>

    <!-- Tabs -->
    <div class="border-b border-gray-700 mb-6 overflow-x-auto">
      <nav class="-mb-px flex space-x-8 min-w-max px-1">
        <button
          v-for="tab in tabs"
          :key="tab.id"
          @click="activeTab = tab.id"
          :class="[
            activeTab === tab.id
              ? 'border-blue-500 text-blue-500'
              : 'border-transparent text-gray-400 hover:text-gray-300 hover:border-gray-300',
            'whitespace-nowrap py-4 px-1 border-b-2 font-medium text-sm'
          ]"
        >
          {{ tab.label }}
        </button>
      </nav>
    </div>

    <!-- Content -->
    <div class="bg-gray-800 rounded-lg p-6 min-h-[600px]">
      
      <ContainersTab v-if="activeTab === 'containers'" :containers="containers" @changed="fetchContainers" />
      <SecretsTab v-else-if="activeTab === 'secrets'" :service="serviceName" />
      <BackupsTab v-else-if="activeTab === 'backups'" :service="serviceName" />
      <ActionsTab v-else-if="activeTab === 'actions'" :service="serviceName" :actions="actions" />
      <FilesTab v-else-if="activeTab === 'files'" :service="serviceName" />
      <DiffTab v-else-if="activeTab === 'diff'" :service="serviceName" />
      <HistoryTab v-else-if="activeTab === 'history'" :service="serviceName" />
      <LogsTab v-else v-model="selectedContainer" :containers="containers" />
    </div>
  </div>
</template>
