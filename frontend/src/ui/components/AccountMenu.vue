<script setup lang="ts">
import { ref } from 'vue'
import { roleLabel } from '../../domain/account'
import { useDialog } from '../composables/useDialog'
import { useAuthStore } from '../stores/auth'
import { useNotificationStore } from '../stores/notifications'
import AuditModal from './AuditModal.vue'
import PasswordForm from './PasswordForm.vue'
import UsersModal from './UsersModal.vue'

const auth = useAuthStore()
const notifications = useNotificationStore()
const showUsers = ref(false)
const showAudit = ref(false)
const showPassword = ref(false)
const passwordDialog = ref<HTMLElement | null>(null)

useDialog(() => showPassword.value, passwordDialog, () => (showPassword.value = false))

const changed = () => {
  showPassword.value = false
  notifications.success('Your password was changed. Your other sessions were signed out.')
}
</script>

<template>
  <div class="flex flex-wrap justify-end items-center gap-3 mb-2 text-xs text-gray-500" data-testid="account-menu">
    <span v-if="auth.who" data-testid="who">
      {{ auth.who.username }} · {{ roleLabel(auth.who.role) }}
    </span>
    <button v-if="auth.who?.source === 'local'" class="hover:text-white" @click="showPassword = true">Change password</button>
    <button v-if="auth.can('admin')" class="hover:text-white" @click="showUsers = true">Users</button>
    <button v-if="auth.can('admin')" class="hover:text-white" @click="showAudit = true">Audit log</button>
    <button class="hover:text-white" @click="auth.logout">Log out</button>
  </div>

  <UsersModal :isOpen="showUsers" @close="showUsers = false" />
  <AuditModal :isOpen="showAudit" @close="showAudit = false" />

  <div v-if="showPassword" class="fixed inset-0 bg-black/70 flex items-center justify-center z-50 p-4">
    <div
      ref="passwordDialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="password-title"
      tabindex="-1"
      class="bg-gray-800 rounded-lg shadow-xl border border-gray-700 w-full max-w-md p-6 focus:outline-none"
    >
      <h2 id="password-title" class="text-xl font-bold text-white mb-4">Change password</h2>
      <PasswordForm @done="changed" @cancel="showPassword = false" />
    </div>
  </div>
</template>
