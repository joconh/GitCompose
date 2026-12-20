<script setup lang="ts">
import { computed, ref } from 'vue'
import { MIN_PASSWORD } from '../../domain/account'
import { useGateways } from '../gateways'

defineProps<{ forced?: boolean }>()
const emit = defineEmits<{ done: []; cancel: [] }>()

const { auth } = useGateways()
const current = ref('')
const replacement = ref('')
const again = ref('')
const failure = ref<string | null>(null)
const busy = ref(false)

const mismatch = computed(() => again.value !== '' && again.value !== replacement.value)

const submit = async () => {
  if (replacement.value !== again.value) {
    failure.value = 'The two new passwords differ.'
    return
  }
  busy.value = true
  failure.value = null
  try {
    await auth.changePassword(current.value, replacement.value)
    emit('done')
  } catch (error) {
    failure.value = error instanceof Error ? error.message : 'Could not change the password.'
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <form class="space-y-4" @submit.prevent="submit">
    <p v-if="forced" class="text-sm text-yellow-300" data-testid="forced-change">
      An administrator set this password for you. Choose your own to continue.
    </p>
    <label class="block text-sm text-gray-400">
      {{ forced ? 'Password you were given' : 'Current password' }}
      <input v-model="current" type="password" autocomplete="current-password" required
        class="mt-1 w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 px-3 focus:ring-2 focus:ring-blue-500 outline-none">
    </label>
    <label class="block text-sm text-gray-400">
      New password (at least {{ MIN_PASSWORD }} characters)
      <input v-model="replacement" type="password" autocomplete="new-password" required :minlength="MIN_PASSWORD"
        class="mt-1 w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 px-3 focus:ring-2 focus:ring-blue-500 outline-none">
    </label>
    <label class="block text-sm text-gray-400">
      New password again
      <input v-model="again" type="password" autocomplete="new-password" required
        class="mt-1 w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 px-3 focus:ring-2 focus:ring-blue-500 outline-none">
    </label>
    <p v-if="mismatch" class="text-sm text-yellow-300" role="status">The two new passwords differ.</p>
    <p v-if="failure" class="text-sm text-red-400" role="alert" data-testid="password-error">{{ failure }}</p>
    <div class="flex gap-2 justify-end">
      <button v-if="!forced" type="button" class="px-4 py-2 bg-gray-700 hover:bg-gray-600 rounded text-sm" @click="emit('cancel')">Cancel</button>
      <button type="submit" :disabled="busy" class="px-4 py-2 bg-blue-600 hover:bg-blue-700 rounded text-sm font-medium disabled:opacity-50">
        Change password
      </button>
    </div>
  </form>
</template>
