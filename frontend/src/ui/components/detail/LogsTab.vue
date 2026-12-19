<script setup lang="ts">
import { FitAddon } from '@xterm/addon-fit'
import { Terminal } from 'xterm'
import 'xterm/css/xterm.css'
import { onMounted, onUnmounted, ref, watch } from 'vue'
import type { Subscription } from '../../../application/ports'
import type { Container } from '../../../domain/container'
import { useGateways } from '../../gateways'
import { useAuthStore } from '../../stores/auth'

defineProps<{ containers: Container[] }>()
const selected = defineModel<string>({ required: true })

const { logs } = useGateways()
const auth = useAuthStore()
const terminalContainer = ref<HTMLElement | null>(null)
let terminal: Terminal | null = null
let fitAddon: FitAddon | null = null
let subscription: Subscription | null = null

/** The same output as plain text, which a screen reader can read and a user can select and search. */
const MAX_LINES = 1000
// eslint-disable-next-line no-control-regex
const ANSI = /\x1b\[[0-9;?]*[ -/]*[@-~]/g
let lines: string[] = []
let partial = ''
const textView = ref(false)
const text = ref('')
let textTimer: ReturnType<typeof setTimeout> | undefined

const refreshText = () => {
  textTimer = undefined
  text.value = lines.join('\n')
}

const record = (chunk: string) => {
  const parts = (partial + chunk.replace(ANSI, '').replace(/\r/g, '')).split('\n')
  partial = parts.pop() ?? ''
  lines.push(...parts)
  if (lines.length > MAX_LINES) lines = lines.slice(-MAX_LINES)
  // Updated at most a few times a second: a busy log would flood a reader.
  if (textView.value && textTimer === undefined) textTimer = setTimeout(refreshText, 500)
}

const toggleText = () => {
  textView.value = !textView.value
  if (textView.value) refreshText()
}

const fit = () => fitAddon?.fit()
const note = (colour: number, text: string) => terminal?.writeln(`\x1b[${colour}m--- ${text} ---\x1b[0m`)

/** A dropped stream is retried with a growing pause, a few times. */
const MAX_RETRIES = 8
let retries = 0
let retryTimer: ReturnType<typeof setTimeout> | undefined

const stopRetrying = () => {
  clearTimeout(retryTimer)
  retryTimer = undefined
}

const dropped = async (what: string) => {
  subscription = null
  // A closed stream can also mean the session ended: then log in again
  // instead of retrying.
  await auth.check()
  if (auth.state !== 'in') return
  if (retries >= MAX_RETRIES) {
    note(31, `${what}; press Reconnect`)
    return
  }
  const pause = Math.min(1000 * 2 ** retries, 15000)
  retries += 1
  note(33, `${what}; reconnecting in ${Math.round(pause / 1000)}s`)
  retryTimer = setTimeout(() => open(), pause)
}

const open = () => {
  subscription?.close()
  subscription = null
  if (!selected.value) return
  subscription = logs.follow(selected.value, {
    onOpen: () => {
      retries = 0
      note(32, 'Connected to container logs')
    },
    onData: (chunk) => {
      terminal?.write(chunk)
      record(chunk)
    },
    // An error is followed by a close, which does the retrying.
    onError: () => note(31, 'Connection error'),
    onClose: () => void dropped('Connection closed'),
  })
}

/** What the Reconnect button and a change of container do: start afresh. */
const connect = () => {
  stopRetrying()
  retries = 0
  terminal?.clear()
  lines = []
  partial = ''
  text.value = ''
  open()
}

onMounted(() => {
  terminal = new Terminal({
    convertEol: true,
    fontFamily: 'Menlo, Monaco, "Courier New", monospace',
    fontSize: 12,
    theme: { background: '#1f2937', foreground: '#d1d5db' },
  })
  fitAddon = new FitAddon()
  terminal.loadAddon(fitAddon)
  if (terminalContainer.value) {
    terminal.open(terminalContainer.value)
    fit()
  }
  window.addEventListener('resize', fit)
  connect()
})

watch(selected, connect)

onUnmounted(() => {
  stopRetrying()
  clearTimeout(textTimer)
  window.removeEventListener('resize', fit)
  subscription?.close()
  terminal?.dispose()
})
</script>

<template>
  <div class="h-full">
    <div class="mb-4 flex space-x-4">
      <select 
        v-model="selected" 
        class="bg-gray-700 text-white border-none rounded px-3 py-2 text-sm focus:ring-2 focus:ring-blue-500"
      >
        <option v-for="c in containers" :key="c.id" :value="c.id">
          {{ c.name }}
        </option>
      </select>
      <button @click="connect" class="text-gray-400 hover:text-white text-sm">
        Reconnect
      </button>
      <button
        @click="toggleText"
        :aria-pressed="textView"
        class="text-gray-400 hover:text-white text-sm"
      >
        Text view
      </button>
    </div>
    <!-- Plain text, for screen readers, selection and search -->
    <pre
      v-if="textView"
      role="log"
      aria-label="Container logs"
      aria-live="off"
      tabindex="0"
      class="rounded overflow-auto h-[500px] border border-gray-700 bg-[#1f2937] p-2 text-xs text-gray-300 whitespace-pre-wrap"
    >{{ text }}</pre>
    <!-- Terminal Container -->
    <div
      v-show="!textView"
      class="rounded overflow-hidden h-[500px] border border-gray-700 bg-[#1f2937] pl-2 pt-2"
    >
      <div ref="terminalContainer" class="w-full h-full"></div>
    </div>
  </div>
</template>
