<script setup lang="ts">
import { onMounted, ref } from 'vue'
import ServiceList from '../components/ServiceList.vue'
import StatusCard from '../components/StatusCard.vue'
import SystemModal from '../components/SystemModal.vue'
import { useAuthStore } from '../stores/auth'
import { useStatusStore } from '../stores/status'

const statusStore = useStatusStore()
const auth = useAuthStore()
const showSystemModal = ref(false)

onMounted(() => {
  statusStore.fetchStatus()
  statusStore.fetchServices()
})
</script>

<template>
  <div class="space-y-8">
    <header class="flex flex-col lg:flex-row justify-between items-start lg:items-center gap-4">
      <div>
        <h1 class="text-3xl font-bold text-blue-400">Git-Compose Dashboard</h1>
        <button 
          v-if="auth.can('admin')"
          @click="showSystemModal = true"
          class="mt-3 px-3 py-1.5 bg-gray-700 hover:bg-gray-600 text-gray-200 text-xs font-semibold rounded shadow-sm flex items-center transition-colors border border-gray-600"
        >
          <svg class="w-4 h-4 mr-2 text-yellow-500" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10.325 4.317c.426-1.756 2.924-1.756 3.35 0a1.724 1.724 0 002.573 1.066c1.543-.94 3.31.826 2.37 2.37a1.724 1.724 0 001.065 2.572c1.756.426 1.756 2.924 0 3.35a1.724 1.724 0 00-1.066 2.573c.94 1.543-.826 3.31-2.37 2.37a1.724 1.724 0 00-2.572 1.065c-.426 1.756-2.924 1.756-3.35 0a1.724 1.724 0 00-2.573-1.066c-1.543.94-3.31-.826-2.37-2.37a1.724 1.724 0 00-1.065-2.572c-1.756-.426-1.756-2.924 0-3.35a1.724 1.724 0 001.066-2.573c-.94-1.543.826-3.31 2.37-2.37.996.608 2.296.07 2.572-1.065z"></path>
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z"></path>
          </svg>
          System Maintenance
        </button>
      </div>
      <StatusCard class="w-full lg:w-auto" />
    </header>
    
    <main>
      <ServiceList />
    </main>

    <SystemModal :isOpen="showSystemModal" @close="showSystemModal = false" />
  </div>
</template>
