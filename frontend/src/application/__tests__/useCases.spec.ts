import { describe, it, expect, vi } from 'vitest'
import { deployAndRefresh, pruneAndMeasure, syncAndRefresh } from '../useCases'

const status = { version: '1.1.0', isRunning: true, lastSync: null, lastCommitHash: null, lastCommitMessage: null }
const empty = { count: 0, bytes: 0 }
const usage = { images: empty, containers: empty, volumes: empty }
const report = {
  reclaimedBytes: 1, deletedImages: 0, deletedContainers: 0,
  deletedNetworks: 0, deletedVolumes: 0, buildCacheBytes: 0,
}

const serviceGateway = () => ({
  getStatus: vi.fn().mockResolvedValue(status),
  listServices: vi.fn().mockResolvedValue([]),
  listSyncStates: vi.fn().mockResolvedValue({}),
  listImageUpdates: vi.fn().mockResolvedValue({}),
  sync: vi.fn().mockResolvedValue(undefined),
  previewSync: vi.fn().mockResolvedValue({ upToDate: true, from: null, to: null, rewritten: false, services: [] }),
  deploy: vi.fn().mockResolvedValue(undefined),
  rollback: vi.fn().mockResolvedValue(undefined),
  resume: vi.fn().mockResolvedValue(undefined),
})

describe('use cases', () => {
  it('reads the status only after the sync finished', async () => {
    const gateway = serviceGateway()
    await expect(syncAndRefresh(gateway)).resolves.toEqual(status)
    expect(gateway.sync.mock.invocationCallOrder[0])
      .toBeLessThan(gateway.getStatus.mock.invocationCallOrder[0]!)
  })

  it('does not refresh services when a deploy fails', async () => {
    const gateway = serviceGateway()
    gateway.deploy.mockRejectedValue(new Error('boom'))
    await expect(deployAndRefresh(gateway, 'web')).rejects.toThrow('boom')
    expect(gateway.listServices).not.toHaveBeenCalled()
  })

  it('returns the prune report with the new disk usage', async () => {
    const gateway = {
      getDiskUsage: vi.fn().mockResolvedValue(usage),
      prune: vi.fn().mockResolvedValue(report),
    }
    await expect(pruneAndMeasure(gateway, false)).resolves.toEqual({ report, usage })
    expect(gateway.prune).toHaveBeenCalledWith(false)
  })
})
