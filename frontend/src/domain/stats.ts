export interface ContainerStats {
  cpu: number
  memory: number
  memoryLimit: number
}

export function memoryPercent(stats: ContainerStats): number {
  return Math.min((stats.memory / (stats.memoryLimit || 1)) * 100, 100)
}
