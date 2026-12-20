<script setup lang="ts">
import { onMounted, ref } from 'vue'
import type { Backup } from '../../../domain/backup'
import { useGateways } from '../../gateways'
import { useAuthStore } from '../../stores/auth'
import { useNotificationStore } from '../../stores/notifications'

const props = defineProps<{ service: string }>()

const gateway = useGateways().backups
const notifications = useNotificationStore()
const auth = useAuthStore()
const backups = ref<Backup[]>([])
const loading = ref(true)
const deletingBackup = ref('')
const backupToDelete = ref('')

onMounted(async () => {
  try {
    backups.value = await gateway.listBackups(props.service)
  } catch (error) {
    console.error(error)
  } finally {
    loading.value = false
  }
})

const deleteBackup = async () => {
  const name = backupToDelete.value
  backupToDelete.value = ''
  deletingBackup.value = name
  try {
    await gateway.deleteBackup(props.service, name)
    backups.value = backups.value.filter((b) => b.name !== name)
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error)
    notifications.error(`Failed to delete backup: ${reason}`)
  } finally {
    deletingBackup.value = ''
  }
}
</script>

<template>
  <div>
      <div>
        <!-- Skeleton Loader -->
        <div v-if="loading" class="animate-pulse">
          <div class="h-8 bg-gray-700 rounded mb-4 w-full"></div>
          <div class="space-y-3">
            <div class="h-6 bg-gray-700/50 rounded w-full"></div>
            <div class="h-6 bg-gray-700/50 rounded w-full"></div>
            <div class="h-6 bg-gray-700/50 rounded w-3/4"></div>
          </div>
        </div>
        
        <div v-else-if="backups.length === 0" class="text-gray-500 text-center py-10">
          <p>No backups found.</p>
          <p class="text-sm mt-2">Backups are created automatically during database migrations.</p>
        </div>
        <div v-else class="overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-700 text-left">
            <thead>
              <tr>
                <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Name</th>
                <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Size</th>
                <th class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider">Date</th>
                <th v-if="auth.can('admin')" class="px-3 py-3 text-xs font-medium text-gray-400 uppercase tracking-wider text-right">Actions</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-700">
              <tr v-for="backup in backups" :key="backup.name">
                <td class="px-3 py-4 text-sm text-white font-mono">{{ backup.name }}</td>
                <td class="px-3 py-4 text-sm text-gray-300">{{ backup.size }}</td>
                <td class="px-3 py-4 text-sm text-gray-400">{{ backup.date }}</td>
                <td v-if="auth.can('admin')" class="px-3 py-4 text-sm text-right">
                  <button 
                    @click="backupToDelete = backup.name"
                    :disabled="deletingBackup === backup.name"
                    class="text-red-400 hover:text-red-300 disabled:opacity-50"
                    title="Delete Backup"
                  >
                    <span v-if="deletingBackup === backup.name" class="animate-pulse">Deleting...</span>
                    <svg v-else xmlns="http://www.w3.org/2000/svg" class="h-5 w-5 inline" viewBox="0 0 20 20" fill="currentColor">
                      <path fill-rule="evenodd" d="M9 2a1 1 0 00-.894.553L7.382 4H4a1 1 0 000 2v10a2 2 0 002 2h8a2 2 0 002-2V6a1 1 0 100-2h-3.382l-.724-1.447A1 1 0 0011 2H9zM7 8a1 1 0 012 0v6a1 1 0 11-2 0V8zm5-1a1 1 0 00-1 1v6a1 1 0 102 0V8a1 1 0 00-1-1z" clip-rule="evenodd" />
                    </svg>
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>

    <!-- Delete Confirmation Modal -->
    <div v-if="backupToDelete" class="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
      <div class="bg-gray-800 rounded-lg p-6 max-w-md w-full mx-4 border border-gray-700">
        <h3 class="text-lg font-semibold text-white mb-4">Delete Backup</h3>
        <p class="text-gray-300 mb-2">Are you sure you want to delete this backup?</p>
        <p class="text-sm text-gray-400 font-mono mb-4 break-all">{{ backupToDelete }}</p>
        <p class="text-red-400 text-sm mb-6">⚠️ This action cannot be undone.</p>
        <div class="flex justify-end space-x-3">
          <button 
            @click="backupToDelete = ''"
            class="px-4 py-2 text-gray-400 hover:text-white transition"
          >
            Cancel
          </button>
          <button 
            @click="deleteBackup"
            class="px-4 py-2 bg-red-600 hover:bg-red-700 text-white rounded transition"
          >
            Delete
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
