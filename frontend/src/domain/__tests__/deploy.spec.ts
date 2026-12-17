import { describe, it, expect } from 'vitest'
import { formatDuration, shortCommit } from '../deploy'

describe('deploy', () => {
  it('shortens a commit to seven characters', () => {
    expect(shortCommit('abcdef1234567890')).toBe('abcdef1')
    expect(shortCommit('abc')).toBe('abc')
  })

  it('formats how long a deploy took', () => {
    const at = (s: string) => `2026-03-10T09:${s}Z`
    expect(formatDuration(at('00:00'), at('00:00'))).toBe('0s')
    expect(formatDuration(at('00:00'), at('00:42'))).toBe('42s')
    expect(formatDuration(at('00:00'), at('02:05'))).toBe('2m 5s')
  })

  it('shows nothing for times it cannot compare', () => {
    expect(formatDuration('x', '2026-03-10T09:00:00Z')).toBe('')
    expect(formatDuration('2026-03-10T09:00:10Z', '2026-03-10T09:00:00Z')).toBe('')
  })
})
