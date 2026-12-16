export interface SystemStatus {
  version: string | null
  isRunning: boolean
  lastSync: string | null
  lastCommitHash: string | null
  lastCommitMessage: string | null
}

export interface ResourceUsage {
  count: number
  bytes: number
}

export interface DiskUsage {
  images: ResourceUsage
  containers: ResourceUsage
  volumes: ResourceUsage
}

export interface PruneReport {
  reclaimedBytes: number
  deletedImages: number
  deletedContainers: number
  deletedNetworks: number
  deletedVolumes: number
  buildCacheBytes: number
}
