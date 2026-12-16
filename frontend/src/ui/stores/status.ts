import { defineStore } from 'pinia'
import { ref } from 'vue'
import { deployAndRefresh, syncAndRefresh } from '../../application/useCases'
import type { Service } from '../../domain/service'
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

  async function fetchStatus() {
    try {
      system.value = await gateway.getStatus()
    } catch (error) {
      console.error(error)
    }
  }
  async function fetchServices() {
    try {
      services.value = await gateway.listServices()
    } catch (error) {
      console.error(error)
    }
  }
  async function triggerSync() {
    syncing.value = true
    try {
      system.value = await syncAndRefresh(gateway)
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
    } catch (error) {
      console.error(error)
      notifications.error(`Deploy failed: ${reason(error)}`)
    }
  }

  return { system, services, syncing, fetchStatus, fetchServices, triggerSync, deploy }
})
