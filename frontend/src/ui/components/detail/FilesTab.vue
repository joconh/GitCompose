<script setup lang="ts">
import { VueMonacoEditor } from '@guolao/vue-monaco-editor'
import { onMounted, ref } from 'vue'
import { languageForFile } from '../../../domain/files'
import { useGateways } from '../../gateways'

const props = defineProps<{ service: string }>()

const { inspector } = useGateways()
const files = ref<Record<string, string>>({})
const activeFile = ref('')

const MONACO_EDITOR_OPTIONS = {
  automaticLayout: true,
  formatOnType: true,
  formatOnPaste: true,
  theme: 'vs-dark',
  readOnly: true,
  minimap: { enabled: false },
}

onMounted(async () => {
  try {
    files.value = await inspector.getFiles(props.service)
    activeFile.value = Object.keys(files.value)[0] ?? ''
  } catch (error) {
    console.error(error)
  }
})
</script>

<template>
  <div class="flex h-full min-h-[500px]">
    <!-- Sidebar -->
    <div class="w-1/4 border-r border-gray-700 pr-4 overflow-y-auto max-h-[600px]">
      <ul class="space-y-1">
        <li v-for="fname in Object.keys(files)" :key="fname">
          <button 
            @click="activeFile = fname"
            :class="[
              'w-full text-left px-3 py-2 rounded text-sm break-all',
              activeFile === fname ? 'bg-blue-900/50 text-blue-300' : 'text-gray-400 hover:bg-gray-700'
            ]"
          >
            {{ fname }}
          </button>
        </li>
      </ul>
    </div>
    <!-- Code View with Monaco -->
    <div class="w-3/4 pl-4 h-[600px] bg-[#1e1e1e] rounded overflow-hidden">
      <vue-monaco-editor
        v-if="activeFile"
        :value="files[activeFile]"
        :language="languageForFile(activeFile)"
        :options="MONACO_EDITOR_OPTIONS"
        theme="vs-dark"
        class="h-full w-full"
      />
      <div v-else class="h-full flex items-center justify-center text-gray-500">
        Select a file to view content
      </div>
    </div>
  </div>
</template>
