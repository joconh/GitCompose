import { describe, it, expect } from 'vitest'
import { parseChange, withContext, type DiffLine } from '../diff'

const same = (text: string): DiffLine => ({ change: 'same', text })
const added = (text: string): DiffLine => ({ change: 'added', text })

describe('diff', () => {
  it('knows the changes and shows an unknown one as unchanged', () => {
    expect(parseChange('added')).toBe('added')
    expect(parseChange('removed')).toBe('removed')
    expect(parseChange('moved')).toBe('same')
  })

  it('keeps three lines around a change and marks the gaps', () => {
    const lines = [
      ...Array.from({ length: 10 }, (_, i) => same(`a${i}`)),
      added('x'),
      ...Array.from({ length: 10 }, (_, i) => same(`b${i}`)),
    ]
    const shown = withContext(lines)
    expect(shown.map((l) => (l === null ? '…' : l.text))).toEqual(
      ['…', 'a7', 'a8', 'a9', 'x', 'b0', 'b1', 'b2', '…'])
  })

  it('shows a short file whole and an unchanged long one as a single gap', () => {
    expect(withContext([same('a'), added('b'), same('c')])).toHaveLength(3)
    expect(withContext(Array.from({ length: 20 }, (_, i) => same(`l${i}`)))).toEqual([null])
    expect(withContext([])).toEqual([])
  })
})
