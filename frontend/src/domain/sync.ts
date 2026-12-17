/** Where a service stands against what Git asks for. */
export type SyncState = 'synced' | 'out_of_sync' | 'failed' | 'progressing' | 'unknown'

const labels: Record<SyncState, string> = {
  synced: 'Synced',
  out_of_sync: 'Out of sync',
  failed: 'Failed',
  progressing: 'Progressing',
  unknown: 'Unknown',
}

/** A state this version does not know is shown as unknown, not hidden. */
export function parseSyncState(value: string): SyncState {
  return Object.hasOwn(labels, value) ? (value as SyncState) : 'unknown'
}

export const syncLabel = (state: SyncState): string => labels[state]
