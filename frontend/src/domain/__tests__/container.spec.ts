import { describe, it, expect } from 'vitest'
import { languageForFile } from '../files'
import { memoryPercent } from '../stats'
import { detailTabs } from '../tabs'

describe('languageForFile', () => {
  it.each([
    ['docker-compose.yml', 'yaml'], ['a.YAML', 'yaml'], ['c.json', 'json'], ['run.sh', 'shell'],
    ['q.sql', 'sql'], ['Dockerfile', 'dockerfile'], ['nginx.conf', 'plaintext'], ['', 'plaintext'],
  ])('maps %s to %s', (file, language) => {
    expect(languageForFile(file)).toBe(language)
  })
})

describe('memoryPercent', () => {
  it('is the share of the limit, capped at 100', () => {
    expect(memoryPercent({ cpu: 0, memory: 25, memoryLimit: 100 })).toBe(25)
    expect(memoryPercent({ cpu: 0, memory: 500, memoryLimit: 100 })).toBe(100)
  })
  it('does not divide by zero', () => {
    expect(memoryPercent({ cpu: 0, memory: 0, memoryLimit: 0 })).toBe(0)
  })
})

describe('detailTabs', () => {
  it('offers backups only when a container has migrations enabled', () => {
    expect(detailTabs([{ migrationEnabled: false }]).map((t) => t.id))
      .toEqual(['containers', 'secrets', 'files', 'diff', 'history', 'logs'])
    expect(detailTabs([{ migrationEnabled: true }]).map((t) => t.id))
      .toEqual(['containers', 'secrets', 'backups', 'files', 'diff', 'history', 'logs'])
  })
})
