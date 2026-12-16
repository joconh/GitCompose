import { describe, it, expect } from 'vitest'
import type { Service } from '../service'
import {
  availableFilters, countByStatus, defaultSort, selectServices, toggleSort,
} from '../serviceList'

const service = (name: string, status: string, lastUpdated: string | null = null): Service =>
  ({ name, status, lastUpdated })

const services = [
  service('beta', 'running', '2024-01-02T00:00:00Z'),
  service('Alpha', 'unhealthy', '2024-01-01T00:00:00Z'),
  service('gamma', 'failed'),
  service('delta', 'unknown', '2024-01-03T00:00:00Z'),
]
const names = (list: Service[]) => list.map((s) => s.name)
const all = { search: '', status: 'all' }

describe('countByStatus', () => {
  it('counts every service and each status', () => {
    expect(countByStatus(services)).toEqual({ all: 4, running: 1, unhealthy: 1, failed: 1, unknown: 1 })
  })
  it('counts an empty status as unknown', () => {
    expect(countByStatus([service('a', '')])).toEqual({ all: 1, unknown: 1 })
  })
})

describe('availableFilters', () => {
  it('lists "all" then present statuses by priority, never "unknown"', () => {
    expect(availableFilters(services)).toEqual(['all', 'failed', 'unhealthy', 'running'])
  })
})

describe('selectServices', () => {
  it('puts the most severe first by default', () => {
    expect(names(selectServices(services, all, defaultSort))).toEqual(['gamma', 'Alpha', 'beta', 'delta'])
  })
  it('searches names ignoring case', () => {
    expect(names(selectServices(services, { search: 'ALP', status: 'all' }, defaultSort))).toEqual(['Alpha'])
  })
  it('filters by status', () => {
    expect(names(selectServices(services, { search: '', status: 'running' }, defaultSort))).toEqual(['beta'])
  })
  it('sorts by name ignoring case', () => {
    expect(names(selectServices(services, all, { by: 'name', order: 'asc' })))
      .toEqual(['Alpha', 'beta', 'delta', 'gamma'])
  })
  it('sorts by update time, treating a missing one as oldest', () => {
    expect(names(selectServices(services, all, { by: 'updated', order: 'desc' })))
      .toEqual(['delta', 'beta', 'Alpha', 'gamma'])
  })
  it('does not mutate its input', () => {
    const input = [...services]
    selectServices(input, all, { by: 'name', order: 'asc' })
    expect(input).toEqual(services)
  })
})

describe('toggleSort', () => {
  it('flips the order of the current field', () => {
    expect(toggleSort(defaultSort, 'severity')).toEqual({ by: 'severity', order: 'asc' })
  })
  it('starts names ascending and the other fields descending', () => {
    expect(toggleSort(defaultSort, 'name')).toEqual({ by: 'name', order: 'asc' })
    expect(toggleSort(defaultSort, 'updated')).toEqual({ by: 'updated', order: 'desc' })
  })
})
