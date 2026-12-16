import { describe, it, expect } from 'vitest'
import { formatBytes, formatDateTime } from '../format'

describe('formatBytes', () => {
  it.each([
    [0, '0 B'], [Number.NaN, '0 B'], [512, '512 B'], [1024, '1 KB'],
    [1536, '1.5 KB'], [5 * 1024 ** 3, '5 GB'],
  ])('formats %s', (bytes, expected) => {
    expect(formatBytes(bytes)).toBe(expected)
  })
})

describe('formatDateTime', () => {
  it('uses the fallback when there is no date', () => {
    expect(formatDateTime(null, 'short', 'Never')).toBe('Never')
  })
  it('returns the raw value when it is not a date', () => {
    expect(formatDateTime('not-a-date', 'short', 'Never')).toBe('not-a-date')
  })
  it('formats a valid date', () => {
    expect(formatDateTime('2024-03-05T10:00:00Z', 'long', 'Never')).toContain('2024')
  })
})
