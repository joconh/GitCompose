<script setup lang="ts">
import { ref } from 'vue'
import { MIN_PASSWORD, parseRole, roleLabel, roles, type Account, type Role } from '../../domain/account'
import { formatDateTime } from '../../domain/format'
import { useDialog } from '../composables/useDialog'
import { useGateways } from '../gateways'
import { useNotificationStore } from '../stores/notifications'

const props = defineProps<{ isOpen: boolean }>()
const emit = defineEmits<{ close: [] }>()

const { accounts } = useGateways()
const notifications = useNotificationStore()
const dialog = ref<HTMLElement | null>(null)
const list = ref<Account[]>([])
const loading = ref(false)
const failure = ref<string | null>(null)

const newName = ref('')
const newPassword = ref('')
const newRole = ref<Role>('viewer')
/** The person whose password is being replaced, and the one being deleted. */
const resetting = ref<number | null>(null)
const resetPassword = ref('')
const deleting = ref<number | null>(null)

const reason = (error: unknown) => (error instanceof Error ? error.message : String(error))

const load = async () => {
  loading.value = true
  failure.value = null
  try {
    list.value = await accounts.list()
  } catch (error) {
    failure.value = reason(error)
  } finally {
    loading.value = false
  }
}

/** Runs a change and reloads, showing what the server said if it refused. */
const act = async (work: () => Promise<unknown>) => {
  failure.value = null
  try {
    await work()
    await load()
  } catch (error) {
    failure.value = reason(error)
  }
}

const create = () =>
  act(async () => {
    await accounts.create(newName.value, newPassword.value, newRole.value)
    notifications.success(`Created ${newName.value}. They must choose a new password when they sign in.`)
    newName.value = ''
    newPassword.value = ''
  })

const setRole = (account: Account, value: string) => act(() => accounts.update(account.id, { role: parseRole(value) }))
const toggle = (account: Account) => act(() => accounts.update(account.id, { disabled: !account.disabled }))
const reset = (account: Account) =>
  act(async () => {
    await accounts.resetPassword(account.id, resetPassword.value)
    notifications.success(`${account.username} must choose a new password at the next sign-in.`)
    resetting.value = null
    resetPassword.value = ''
  })
const remove = (account: Account) =>
  act(async () => {
    await accounts.remove(account.id)
    deleting.value = null
  })

useDialog(() => props.isOpen, dialog, () => emit('close'), () => {
  resetting.value = null
  deleting.value = null
  void load()
})
</script>

<template>
  <div v-if="isOpen" class="fixed inset-0 bg-black/70 flex items-center justify-center z-50 p-4">
    <div
      ref="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="users-title"
      tabindex="-1"
      class="bg-gray-800 rounded-lg shadow-xl border border-gray-700 w-full max-w-4xl max-h-[90vh] overflow-y-auto focus:outline-none"
    >
      <div class="flex justify-between items-center p-6 border-b border-gray-700">
        <h2 id="users-title" class="text-xl font-bold text-white">Users</h2>
        <button aria-label="Dismiss" class="text-gray-400 hover:text-white" @click="emit('close')">
          <svg class="w-6 h-6" aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path>
          </svg>
        </button>
      </div>

      <div class="p-6 space-y-6">
        <form class="grid grid-cols-1 md:grid-cols-5 gap-3 items-end" @submit.prevent="create">
          <label class="text-xs text-gray-400">Username
            <input v-model="newName" required class="mt-1 w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 px-3 text-sm">
          </label>
          <label class="text-xs text-gray-400 md:col-span-2">Temporary password (at least {{ MIN_PASSWORD }})
            <input v-model="newPassword" type="password" autocomplete="new-password" required :minlength="MIN_PASSWORD"
              class="mt-1 w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 px-3 text-sm">
          </label>
          <label class="text-xs text-gray-400">Role
            <select v-model="newRole" class="mt-1 w-full bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-2 px-3 text-sm">
              <option v-for="r in roles" :key="r" :value="r">{{ roleLabel(r) }}</option>
            </select>
          </label>
          <button type="submit" class="px-4 py-2 bg-blue-600 hover:bg-blue-700 rounded text-sm font-medium">Add user</button>
        </form>

        <p v-if="failure" role="alert" class="text-sm text-red-400" data-testid="users-error">{{ failure }}</p>
        <p v-if="loading" class="text-gray-400">Loading...</p>
        <p v-else-if="list.length === 0" class="text-gray-400" data-testid="users-empty">
          No users yet. Until you add one, everybody signs in with the admin token.
        </p>

        <ul v-else class="divide-y divide-gray-700">
          <li v-for="a in list" :key="a.id" class="py-3" data-testid="user">
            <div class="flex flex-wrap items-center gap-3">
              <span class="font-medium text-white">{{ a.username }}</span>
              <span class="text-xs text-gray-500">{{ a.source === 'oidc' ? 'OIDC' : 'password' }}</span>
              <span v-if="a.disabled" class="text-xs text-red-400 border border-red-800 rounded px-1.5">disabled</span>
              <span v-if="a.mustChange" class="text-xs text-yellow-300 border border-yellow-800 rounded px-1.5">must change password</span>
              <span class="text-xs text-gray-500">
                {{ a.lastLogin ? `last sign-in ${formatDateTime(a.lastLogin, 'short', '')}` : 'never signed in' }}
              </span>
              <span v-if="a.email" class="text-xs text-gray-500">{{ a.email }}</span>
              <div class="ml-auto flex flex-wrap items-center gap-2">
                <select
                  :value="a.role"
                  :aria-label="`Role of ${a.username}`"
                  class="bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-1 px-2 text-sm"
                  @change="setRole(a, ($event.target as HTMLSelectElement).value)"
                >
                  <option v-for="r in roles" :key="r" :value="r">{{ roleLabel(r) }}</option>
                </select>
                <button class="px-2 py-1 text-xs bg-gray-700 hover:bg-gray-600 rounded" @click="toggle(a)">
                  {{ a.disabled ? 'Enable' : 'Disable' }}
                </button>
                <button v-if="a.source === 'local'" class="px-2 py-1 text-xs bg-gray-700 hover:bg-gray-600 rounded"
                  @click="resetting = a.id; resetPassword = ''">Reset password</button>
                <button class="px-2 py-1 text-xs bg-red-700 hover:bg-red-600 rounded" @click="deleting = a.id">Delete</button>
              </div>
            </div>
            <form v-if="resetting === a.id" class="mt-3 flex flex-wrap gap-2 items-end" @submit.prevent="reset(a)">
              <label class="text-xs text-gray-400">Temporary password for {{ a.username }}
                <input v-model="resetPassword" type="password" autocomplete="new-password" required :minlength="MIN_PASSWORD"
                  class="mt-1 block bg-gray-900 text-gray-200 border border-gray-700 rounded-md py-1 px-2 text-sm">
              </label>
              <button type="submit" class="px-3 py-1 text-xs bg-blue-600 hover:bg-blue-700 rounded">Set</button>
              <button type="button" class="px-3 py-1 text-xs bg-gray-700 hover:bg-gray-600 rounded" @click="resetting = null">Cancel</button>
            </form>
            <div v-if="deleting === a.id" class="mt-3 flex flex-wrap gap-2 items-center text-sm">
              <span class="text-red-300">Delete {{ a.username }}? Their sessions end.</span>
              <button class="px-3 py-1 text-xs bg-red-700 hover:bg-red-600 rounded" data-testid="confirm-delete" @click="remove(a)">Delete</button>
              <button class="px-3 py-1 text-xs bg-gray-700 hover:bg-gray-600 rounded" @click="deleting = null">Cancel</button>
            </div>
          </li>
        </ul>
      </div>
    </div>
  </div>
</template>
