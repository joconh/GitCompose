<script setup lang="ts">
import { computed, ref } from 'vue'
import {
  availableFilters, countByStatus, defaultSort, selectServices, toggleSort, type SortField,
} from '../../domain/serviceList'
import { pillClass } from '../statusStyles'
import { useStatusStore } from '../stores/status'
import ServiceCard from './ServiceCard.vue'

const store = useStatusStore()
const search = ref('')
const statusFilter = ref('all')
const sort = ref(defaultSort)

const counts = computed(() => countByStatus(store.services))
const filters = computed(() => availableFilters(store.services))
const filteredServices = computed(() =>
  selectServices(store.services, { search: search.value, status: statusFilter.value }, sort.value))

const changeSort = (field: SortField) => {
  sort.value = toggleSort(sort.value, field)
}
const clearFilters = () => {
  search.value = ''
  statusFilter.value = 'all'
}
</script>

<template>
  <div class="space-y-6">
    
    <!-- Toolbar -->
    <div class="bg-gray-800/50 p-4 rounded-lg border border-gray-700 flex flex-col md:flex-row gap-4 justify-between items-center">
      
      <!-- Left: Search & Filter Pills -->
      <div class="flex flex-col md:flex-row gap-4 w-full md:w-auto items-center">
        <!-- Search -->
        <div class="relative w-full md:w-64">
          <input 
            v-model="search"
            type="text" 
            placeholder="Search services..." 
            class="w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 pl-9 pr-4 focus:ring-2 focus:ring-blue-500 focus:border-transparent outline-none text-sm placeholder-gray-500"
          >
          <svg class="w-4 h-4 text-gray-500 absolute left-3 top-2.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"></path>
          </svg>
        </div>

        <!-- Filter Pills -->
        <div class="flex flex-wrap gap-2 justify-center md:justify-start">
          <button 
            v-for="filter in filters" 
            :key="filter"
            @click="statusFilter = filter"
            :class="pillClass(filter, statusFilter === filter)"
          >
            {{ filter }} <span class="opacity-75 ml-1">({{ counts[filter] || 0 }})</span>
          </button>
        </div>
      </div>

      <!-- Right: Sort Controls -->
      <div class="flex items-center space-x-2 text-sm text-gray-400">
        <span class="hidden md:inline">Sort by:</span>
        <div class="flex bg-gray-900 rounded-md p-1 border border-gray-700">
          <button 
            @click="changeSort('severity')"
            :class="`px-3 py-1 rounded ${sort.by === 'severity' ? 'bg-gray-700 text-white shadow-sm' : 'hover:text-gray-200'}`"
            title="Sort by Severity"
          >
            Severity
            <span v-if="sort.by === 'severity'">{{ sort.order === 'asc' ? '↑' : '↓' }}</span>
          </button>
          <button 
            @click="changeSort('name')"
            :class="`px-3 py-1 rounded ${sort.by === 'name' ? 'bg-gray-700 text-white shadow-sm' : 'hover:text-gray-200'}`"
            title="Sort by Name"
          >
            Name
            <span v-if="sort.by === 'name'">{{ sort.order === 'asc' ? '↑' : '↓' }}</span>
          </button>
          <button 
            @click="changeSort('updated')"
            :class="`px-3 py-1 rounded ${sort.by === 'updated' ? 'bg-gray-700 text-white shadow-sm' : 'hover:text-gray-200'}`"
            title="Sort by Last Updated"
          >
            Updated
            <span v-if="sort.by === 'updated'">{{ sort.order === 'asc' ? '↑' : '↓' }}</span>
          </button>
        </div>
      </div>
    </div>

    <!-- Grid -->
    <div v-if="filteredServices.length > 0" class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-6">
      <ServiceCard 
        v-for="service in filteredServices" 
        :key="service.name" 
        :service="service" 
      />
    </div>

    <!-- Empty State -->
    <div v-else class="text-center py-20 text-gray-500">
      <div class="mb-4">
        <svg class="w-16 h-16 mx-auto opacity-20" fill="none" stroke="currentColor" viewBox="0 0 24 24">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9.172 16.172a4 4 0 015.656 0M9 10h.01M15 10h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"></path>
        </svg>
      </div>
      <p class="text-xl font-medium">No services found</p>
      <p class="text-sm mt-2">Try adjusting your search or filters</p>
      <button 
        @click="clearFilters" 
        class="mt-4 text-blue-400 hover:text-blue-300 underline text-sm"
      >
        Clear filters
      </button>
    </div>
  </div>
</template>
