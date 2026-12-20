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

/** What the next sync would do with a service. */
export type PlannedAction = 'deploy' | 'recreate' | 'new' | 'removed' | 'held_manual' | 'held_paused' | 'unknown'

const plannedLabels: Record<PlannedAction, string> = {
  deploy: 'Deploy',
  recreate: 'Deploy, recreating containers',
  new: 'Deploy (new service)',
  removed: 'Removed from Git',
  held_manual: 'Held back: manual sync',
  held_paused: 'Held back: paused by a rollback',
  unknown: 'Unknown',
}

/** An action this version does not know is shown as unknown, not hidden. */
export function parsePlannedAction(value: string): PlannedAction {
  return Object.hasOwn(plannedLabels, value) ? (value as PlannedAction) : 'unknown'
}

export const plannedLabel = (action: PlannedAction): string => plannedLabels[action]

/** Whether the sync would start this service's deploy. */
export const deploysOnSync = (action: PlannedAction): boolean =>
  action === 'deploy' || action === 'recreate' || action === 'new'

export interface PlannedService {
  name: string
  action: PlannedAction
  files: string[]
}

export interface PlannedCommit {
  hash: string
  message: string
}

/** What a sync would do. Nothing has been changed. */
export interface SyncPreview {
  upToDate: boolean
  from: PlannedCommit | null
  to: PlannedCommit | null
  /** The upstream history was rewritten: the clone would be reset to it. */
  rewritten: boolean
  services: PlannedService[]
}
