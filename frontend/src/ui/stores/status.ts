import { defineStore } from 'pinia'
import { ref } from 'vue'
import { deployAndRefresh, syncAndRefresh } from '../../application/useCases'
import type { Service } from '../../domain/service'
import type { ServiceSync } from '../../domain/sync'
import type { SystemStatus } from '../../domain/system'
import { useGateways } from '../gateways'
import { useNotificationStore } from './notifications'

const reason = (error: unknown) => (error instanceof Error ? error.message : String(error))

export const useStatusStore = defineStore('status', () => {
  const gateway = useGateways().services
  const notifications = useNotificationStore()
  const system = ref<SystemStatus>({
    version: null, isRunning: false, lastSync: null, lastCommitHash: null, lastCommitMessage: null,
  })
  const services = ref<Service[]>([])
  const syncing = ref(false)
  const syncStates = ref<Record<string, ServiceSync>>({})
  const imageUpdates = ref<Record<string, string[]>>({})

  /** Since when the agent has not answered; the data shown is from before. */
  const unreachableSince = ref<Date | null>(null)

  async function fetchStatus() {
    try {
      system.value = await gateway.getStatus()
      unreachableSince.value = null
    } catch (error) {
      console.error(error)
      unreachableSince.value ??= new Date()
    }
  }
  async function fetchServices() {
    try {
      services.value = await gateway.listServices()
    } catch (error) {
      console.error(error)
    }
  }
  async function fetchSyncStates() {
    try {
      syncStates.value = await gateway.listSyncStates()
    } catch (error) {
      console.error(error)
    }
  }
  async function fetchImageUpdates() {
    try {
      imageUpdates.value = await gateway.listImageUpdates()
    } catch (error) {
      console.error(error)
    }
  }
  async function triggerSync() {
    syncing.value = true
    try {
      system.value = await syncAndRefresh(gateway)
      void fetchSyncStates()
    } catch (error) {
      console.error(error)
      notifications.error(`Sync failed: ${reason(error)}`)
    } finally {
      syncing.value = false
    }
  }
  async function deploy(name: string) {
    try {
      services.value = await deployAndRefresh(gateway, name)
      void fetchSyncStates()
    } catch (error) {
      console.error(error)
      notifications.error(`Deploy failed: ${reason(error)}`)
    }
  }

  async function rollback(name: string, commit: string): Promise<boolean> {
    try {
      await gateway.rollback(name, commit)
      return true
    } catch (error) {
      console.error(error)
      notifications.error(`Rollback failed: ${reason(error)}`)
      return false
    } finally {
      void fetchSyncStates()
    }
  }

  async function resume(name: string) {
    try {
      await gateway.resume(name)
    } catch (error) {
      console.error(error)
      notifications.error(`Resume failed: ${reason(error)}`)
    } finally {
      void fetchSyncStates()
    }
  }

  return {
    system, services, syncing, unreachableSince, syncStates, fetchStatus, fetchServices, fetchSyncStates, triggerSync, deploy,
    imageUpdates, fetchImageUpdates,
    rollback, resume,
  }
})
