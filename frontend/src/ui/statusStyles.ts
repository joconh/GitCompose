import type { SyncState } from '../domain/sync'

const badges: Record<string, string> = {
  running: 'bg-green-900/30 border-green-700/50 text-green-300',
  partial: 'bg-yellow-900/30 border-yellow-700/50 text-yellow-300',
  unhealthy: 'bg-red-900/30 border-red-700/50 text-red-300',
  restarting: 'bg-blue-900/30 border-blue-700/50 text-blue-300',
  failed: 'bg-red-900/30 border-red-700/50 text-red-300',
}

const syncBadges: Record<SyncState, string> = {
  synced: 'bg-green-900/30 border-green-700/50 text-green-300',
  out_of_sync: 'bg-yellow-900/30 border-yellow-700/50 text-yellow-300',
  failed: 'bg-red-900/30 border-red-700/50 text-red-300',
  progressing: 'bg-blue-900/30 border-blue-700/50 text-blue-300',
  unknown: 'bg-gray-700/50 border-gray-600/50 text-gray-400',
}

const cards: Record<string, string> = {
  running: 'text-green-400 border-green-500/50',
  partial: 'text-yellow-400 border-yellow-500/50',
  restarting: 'text-blue-400 border-blue-500/50',
  unhealthy: 'text-red-400 border-red-500',
  failed: 'text-red-400 border-red-500/50',
}

const pills: Record<string, string> = {
  all: 'bg-blue-600 border-blue-500 text-white',
  running: 'bg-green-600 border-green-500 text-white',
  unhealthy: 'bg-red-600 border-red-500 text-white',
  failed: 'bg-red-700 border-red-600 text-white',
  partial: 'bg-yellow-600 border-yellow-500 text-white',
  restarting: 'bg-blue-500 border-blue-400 text-white',
}

export const badgeClass = (status: string) =>
  badges[status] ?? 'bg-gray-700/50 border-gray-600/50 text-gray-400'

export const cardClass = (status: string) => cards[status] ?? 'text-gray-400 border-gray-600/50'

export function pillClass(filter: string, active: boolean): string {
  const base = 'px-3 py-1.5 rounded-full text-xs font-bold uppercase transition-colors cursor-pointer border'
  const colours = active
    ? (pills[filter] ?? 'bg-gray-600 border-gray-500 text-white')
    : 'bg-gray-800 border-gray-700 text-gray-400 hover:bg-gray-700 hover:text-gray-200'
  return `${base} ${colours}`
}

export function containerStateClass(status: string, state: string): string {
  const value = status.toLowerCase()
  if (value.includes('unhealthy')) return 'text-red-400'
  if (value.includes('starting')) return 'text-blue-400'
  return state === 'running' ? 'text-green-400' : 'text-red-400'
}

export function containerHealthClass(status: string): string {
  const value = status.toLowerCase()
  if (value.includes('unhealthy')) return 'text-red-400 font-bold'
  if (value.includes('starting')) return 'text-blue-400'
  if (value.includes('healthy')) return 'text-green-400'
  return 'text-gray-500'
}

export const syncClass = (state: SyncState) => syncBadges[state]
