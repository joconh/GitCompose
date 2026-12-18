import { describe, it, expect } from 'vitest'
import { heroiconName, parseActionColor } from '../action'
import { detailTabs } from '../tabs'

describe('actions', () => {
  it('names the Heroicon for any spelling, with aliases for the draft names', () => {
    expect(heroiconName('arrow-path')).toBe('ArrowPathIcon')
    expect(heroiconName('ArrowPath')).toBe('ArrowPathIcon')
    expect(heroiconName('arrow_path')).toBe('ArrowPathIcon')
    expect(heroiconName('zap')).toBe('BoltIcon')
    expect(heroiconName('refresh')).toBe('ArrowPathIcon')
    expect(heroiconName('trash')).toBe('TrashIcon')
  })

  it('falls back to blue for a color it does not know', () => {
    expect(parseActionColor('green')).toBe('green')
    expect(parseActionColor('teal')).toBe('blue')
  })

  it('shows the Actions tab only for a service that has actions', () => {
    expect(detailTabs([]).map((t) => t.id)).not.toContain('actions')
    expect(detailTabs([], true).map((t) => t.id)).toContain('actions')
  })
})
