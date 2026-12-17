/** Where a service stands against what Git asks for. */
export type SyncState = 'synced' | 'out_of_sync' | 'failed' | 'progressing' | 'unknown'

const labels: Record<SyncState, string> = {
  synced: 'Synced',
  out_of_sync: 'Out of sync',
  failed: 'Failed',
  progressing: 'Progressing',
  unknown: 'Unknown',
}

/** `manual` services are only deployed on request; Git changes show as out of sync. */
export type SyncPolicy = 'automatic' | 'manual'

/** A policy this version does not know is the safe one: nothing deploys by itself. */
export function parseSyncPolicy(value: string): SyncPolicy {
  return value === 'automatic' ? 'automatic' : 'manual'
}

export interface ServiceSync {
  state: SyncState
  policy: SyncPolicy
  /** The commit it is held at after a rollback, if it is. */
  pausedAt: string | null
  /** The configuration differs though nothing in Git changed: likely a vault secret. */
  secretsChanged: boolean
}

/** A state this version does not know is shown as unknown, not hidden. */
export function parseSyncState(value: string): SyncState {
  return Object.hasOwn(labels, value) ? (value as SyncState) : 'unknown'
}

export const syncLabel = (state: SyncState): string => labels[state]
