<script setup lang="ts">
import { onMounted, ref } from 'vue'
import type { SecretAudit, SecretFileAudit } from '../../../domain/secret'
import { useGateways } from '../../gateways'

const props = defineProps<{ service: string }>()

const { inspector } = useGateways()
const secrets = ref<SecretAudit[]>([])
const files = ref<SecretFileAudit[]>([])
const loading = ref(true)

// Each list loads on its own, so a failure in one still shows the other.
onMounted(async () => {
  await Promise.all([
    inspector.auditSecrets(props.service).then((r) => (secrets.value = r)),
    inspector.auditSecretFiles(props.service).then((r) => (files.value = r)),
  ].map((p) => p.catch(console.error)))
  loading.value = false
})
</script>

<template>
  <div>
    <!-- Skeleton Loader -->
    <div v-if="loading" class="animate-pulse">
      <div class="h-8 bg-gray-700 rounded mb-4 w-full"></div>
      <div class="space-y-3">
        <div class="h-6 bg-gray-700/50 rounded w-full"></div>
        <div class="h-6 bg-gray-700/50 rounded w-full"></div>
        <div class="h-6 bg-gray-700/50 rounded w-full"></div>
        <div class="h-6 bg-gray-700/50 rounded w-3/4"></div>
      </div>
    </div>
    
    <div v-else-if="secrets.length === 0 && files.length === 0" class="text-gray-500 text-center py-10">
      No secrets detected in configuration files.
    </div>
    <template v-else>
    <div v-if="secrets.length > 0" class="overflow-x-auto">
      <table class="min-w-full divide-y divide-gray-700 text-left">
        <thead>
          <tr>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Placeholder</th>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Item ID</th>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Field</th>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Status</th>
            <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Details</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-gray-700">
          <tr v-for="(s, idx) in secrets" :key="idx">
            <td class="px-3 py-4 text-sm text-gray-300 font-mono">{{ s.placeholder }}</td>
            <td class="px-3 py-4 text-sm text-gray-400">{{ s.itemId }}</td>
            <td class="px-3 py-4 text-sm text-gray-400">{{ s.field }}</td>
            <td class="px-3 py-4 text-sm">
              <span v-if="s.status === 'found'" class="px-2 py-1 bg-green-900/50 text-green-400 rounded-full text-xs font-medium">Found</span>
              <span v-else class="px-2 py-1 bg-red-900/50 text-red-400 rounded-full text-xs font-medium">Missing</span>
            </td>
            <td class="px-3 py-4 text-sm text-red-400">{{ s.error || '-' }}</td>
          </tr>
        </tbody>
      </table>
    </div>

    <div v-if="files.length > 0" :class="secrets.length > 0 ? 'mt-8' : ''" data-testid="secret-files">
      <h3 class="text-sm font-medium text-gray-300 mb-3">Encrypted files (SOPS)</h3>
      <div v-for="f in files" :key="f.file" class="mb-5">
        <div class="flex items-center gap-3 mb-2">
          <span class="text-sm text-gray-300 font-mono">{{ f.file }}</span>
          <span v-if="f.error" class="px-2 py-1 bg-red-900/50 text-red-400 rounded-full text-xs font-medium">Cannot decrypt</span>
          <span v-else class="px-2 py-1 bg-green-900/50 text-green-400 rounded-full text-xs font-medium">Decrypts</span>
        </div>
        <p v-if="f.error" class="text-sm text-red-400 mb-2">{{ f.error }}</p>
        <table v-if="f.variables.length > 0" class="min-w-full divide-y divide-gray-700 text-left">
          <thead>
            <tr>
              <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Variable</th>
              <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Used in compose</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-gray-700">
            <tr v-for="v in f.variables" :key="v.name">
              <td class="px-3 py-3 text-sm text-gray-300 font-mono">{{ v.name }}</td>
              <td class="px-3 py-3 text-sm">
                <span v-if="v.used" class="text-gray-400">Yes</span>
                <span v-else class="px-2 py-1 bg-amber-900/50 text-amber-400 rounded-full text-xs font-medium">Not used</span>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>
    </template>
  </div>
</template>
