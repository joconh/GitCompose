import type { Service } from './service'

export type SortField = 'name' | 'updated' | 'severity'
export interface Sort {
  by: SortField
  order: 'asc' | 'desc'
}
export interface Filter {
  search: string
  status: string
}

/** Most severe first, so problems are visible without scrolling. */
export const defaultSort: Sort = { by: 'severity', order: 'desc' }

const severity: Record<string, number> = {
  failed: 50, unhealthy: 40, restarting: 30, partial: 20, stopped: 10, running: 0, unknown: -1,
}
const filterOrder = ['failed', 'unhealthy', 'restarting', 'partial', 'running', 'stopped']

const comparators: Record<SortField, (a: Service, b: Service) => number> = {
  name: (a, b) => compareText(a.name.toLowerCase(), b.name.toLowerCase()),
  updated: (a, b) => timestamp(a) - timestamp(b),
  severity: (a, b) => (severity[a.status] ?? 0) - (severity[b.status] ?? 0),
}

function compareText(a: string, b: string): number {
  if (a === b) return 0
  return a < b ? -1 : 1
}

function timestamp(service: Service): number {
  return service.lastUpdated ? new Date(service.lastUpdated).getTime() : 0
}

export function countByStatus(services: Service[]): Record<string, number> {
  const counts: Record<string, number> = { all: services.length }
  for (const service of services) {
    const status = service.status || 'unknown'
    counts[status] = (counts[status] ?? 0) + 1
  }
  return counts
}

export function availableFilters(services: Service[]): string[] {
  const present = new Set(services.map((s) => s.status))
  return ['all', ...filterOrder.filter((status) => present.has(status))]
}

export function selectServices(services: Service[], filter: Filter, sort: Sort): Service[] {
  const query = filter.search.toLowerCase()
  const direction = sort.order === 'asc' ? 1 : -1
  return services
    .filter((s) => s.name.toLowerCase().includes(query))
    .filter((s) => filter.status === 'all' || s.status === filter.status)
    .sort((a, b) => comparators[sort.by](a, b) * direction)
}

export function toggleSort(current: Sort, by: SortField): Sort {
  if (current.by === by) return { by, order: current.order === 'asc' ? 'desc' : 'asc' }
  return { by, order: by === 'name' ? 'asc' : 'desc' }
}
