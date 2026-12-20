import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import type { Component } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { vi } from 'vitest'
import type { LogHandlers, Gateways } from '../../application/ports'
import type { Container } from '../../domain/container'
import type { ContainerStats } from '../../domain/stats'
import { gatewaysKey } from '../gateways'

export const aContainer = (overrides: Partial<Container> = {}): Container => ({
  id: 'abc', name: 'web-1', status: 'running', state: 'running', uptime: '5m',
  image: 'nginx:1', ports: '80/tcp', migrationEnabled: false, ...overrides,
})

const usage = {
  images: { count: 2, bytes: 2048 },
  containers: { count: 1, bytes: 0 },
  volumes: { count: 0, bytes: 0 },
}
const report = {
  reclaimedBytes: 1024, deletedImages: 3, deletedContainers: 1,
  deletedNetworks: 0, deletedVolumes: 0, buildCacheBytes: 0,
}

export function fakeGateways() {
  const subscription = { close: vi.fn() }
  const logHandlers: LogHandlers[] = []
  const statsListeners: ((stats: ContainerStats) => void)[] = []
  const gateways = {
    auth: {
      hasSession: vi.fn().mockResolvedValue(true),
      login: vi.fn().mockResolvedValue(undefined),
      logout: vi.fn().mockResolvedValue(undefined),
    },
    services: {
      getStatus: vi.fn().mockResolvedValue({
        version: '1.1.0', isRunning: true, lastSync: null, lastCommitHash: 'abcdef123', lastCommitMessage: 'init',
      }),
      listServices: vi.fn().mockResolvedValue([{ name: 'web', status: 'unhealthy', lastUpdated: null }]),
      listSyncStates: vi.fn().mockResolvedValue({}),
      listImageUpdates: vi.fn().mockResolvedValue({}),
      sync: vi.fn().mockResolvedValue(undefined),
      previewSync: vi.fn().mockResolvedValue({ upToDate: true, from: null, to: null, rewritten: false, services: [] }),
      deploy: vi.fn().mockResolvedValue(undefined),
      rollback: vi.fn().mockResolvedValue(undefined),
      resume: vi.fn().mockResolvedValue(undefined),
    },
    inspector: {
      listContainers: vi.fn().mockResolvedValue([aContainer()]),
      getFiles: vi.fn().mockResolvedValue({ 'docker-compose.yml': 'services: {}', '.env': 'A=1' }),
      auditSecrets: vi.fn().mockResolvedValue([]),
      listDeploys: vi.fn().mockResolvedValue([]),
      getDiff: vi.fn().mockResolvedValue({ deployedCommit: null, hasChanges: false, lines: [] }),
    },
    containers: { perform: vi.fn().mockResolvedValue(undefined) },
    backups: {
      listBackups: vi.fn().mockResolvedValue([{ name: 'data_bkp_1', size: '1M', date: 'today' }]),
      deleteBackup: vi.fn().mockResolvedValue(undefined),
    },
    actions: {
      list: vi.fn().mockResolvedValue([]),
      run: vi.fn().mockResolvedValue({
        action: 'Vacuum', startedAt: '2026-03-10T09:00:00Z', finishedAt: '2026-03-10T09:00:02Z',
        outcome: 'succeeded', output: 'VACUUM',
      }),
      runs: vi.fn().mockResolvedValue([]),
    },
    system: {
      getDiskUsage: vi.fn().mockResolvedValue(usage),
      prune: vi.fn().mockResolvedValue(report),
    },
    logs: {
      follow: vi.fn((_id: string, handlers: LogHandlers) => {
        logHandlers.push(handlers)
        return subscription
      }),
    },
    stats: {
      watch: vi.fn((_id: string, listener: (stats: ContainerStats) => void) => {
        statsListeners.push(listener)
        return subscription
      }),
    },
  } satisfies Gateways
  return { gateways, subscription, logHandlers, statsListeners }
}

export async function render(
  component: Component,
  options: { props?: Record<string, unknown>; path?: string; fakes?: ReturnType<typeof fakeGateways>; attach?: boolean } = {},
) {
  const fakes = options.fakes ?? fakeGateways()
  const pinia = createPinia()
  setActivePinia(pinia)
  const empty = { template: '<div />' }
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/', component: empty }, { path: '/service/:name', component: empty }],
  })
  await router.push(options.path ?? '/')
  const wrapper = mount(component, {
    props: options.props,
    attachTo: options.attach ? document.body : undefined,
    global: { plugins: [pinia, router], provide: { [gatewaysKey as symbol]: fakes.gateways } },
  })
  await flushPromises()
  return { wrapper, router, ...fakes }
}

export const button = (wrapper: ReturnType<typeof mount>, label: string) => {
  const found = wrapper.findAll('button')
    .find((b) => b.text().includes(label) || b.attributes('title') === label)
  if (!found) throw new Error(`No button "${label}"`)
  return found
}
