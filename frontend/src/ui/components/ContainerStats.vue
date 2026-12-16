<script setup lang="ts">
import { onUnmounted, ref, watch } from 'vue'
import type { Subscription } from '../../application/ports'
import { formatBytes } from '../../domain/format'
import { memoryPercent } from '../../domain/stats'
import { useGateways } from '../gateways'

const props = defineProps<{ containerId: string; running: boolean }>()

const { stats: statsStream } = useGateways()
const stats = ref({ cpu: 0, memory: 0, memoryLimit: 0 })
let subscription: Subscription | null = null

const disconnect = () => {
  subscription?.close()
  subscription = null
}

watch(() => props.running, (running) => {
  disconnect()
  if (running) {
    subscription = statsStream.watch(props.containerId, (next) => {
      stats.value = next
    })
  }
}, { immediate: true })

onUnmounted(disconnect)
</script>

<template>
  <div class="flex flex-col space-y-1 text-xs">
    <div v-if="running">
      <div class="flex items-center justify-between">
        <span class="text-gray-500">CPU</span>
        <span class="text-gray-300 font-mono">{{ stats.cpu }}%</span>
      </div>
      <div class="w-24 h-1 bg-gray-700 rounded-full overflow-hidden">
        <div class="h-full bg-blue-500 transition-all duration-500" :style="{ width: `${Math.min(stats.cpu, 100)}%` }"></div>
      </div>
      
      <div class="flex items-center justify-between mt-1">
        <span class="text-gray-500">RAM</span>
        <span class="text-gray-300 font-mono">{{ formatBytes(stats.memory) }}</span>
      </div>
      <div class="w-24 h-1 bg-gray-700 rounded-full overflow-hidden">
        <div class="h-full bg-purple-500 transition-all duration-500" :style="{ width: `${memoryPercent(stats)}%` }"></div>
      </div>
    </div>
    <div v-else class="text-xs text-gray-600 italic">Offline</div>
  </div>
</template>
