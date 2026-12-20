import { describe, it, expect } from 'vitest'
import { parseSyncState, syncLabel } from '../sync'

describe('sync state', () => {
  it('knows the states the agent reports', () => {
    for (const state of ['synced', 'out_of_sync', 'failed', 'progressing', 'unknown']) {
      expect(parseSyncState(state)).toBe(state)
    }
  })

  it('shows a state it does not know as unknown', () => {
    expect(parseSyncState('')).toBe('unknown')
    expect(parseSyncState('toString')).toBe('unknown')
  })

  it('has a readable label for each', () => {
    expect(syncLabel('out_of_sync')).toBe('Out of sync')
  })
})

describe('planned actions', () => {
  it('names each one and shows an unknown one as unknown', async () => {
    const { parsePlannedAction, plannedLabel, deploysOnSync } = await import('../sync')
    expect(plannedLabel(parsePlannedAction('recreate'))).toBe('Deploy, recreating containers')
    expect(parsePlannedAction('later')).toBe('unknown')
    expect(['deploy', 'recreate', 'new'].every((a) => deploysOnSync(parsePlannedAction(a)))).toBe(true)
    expect(['removed', 'held_manual', 'held_paused', 'unknown'].some((a) => deploysOnSync(parsePlannedAction(a)))).toBe(false)
  })
})
