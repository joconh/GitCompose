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
