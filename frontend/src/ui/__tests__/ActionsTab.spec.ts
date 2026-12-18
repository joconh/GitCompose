import { describe, it, expect } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import ActionsTab from '../components/detail/ActionsTab.vue'
import type { ServiceAction } from '../../domain/action'
import { button, fakeGateways, render } from './fakes'

const action = (overrides: Partial<ServiceAction> = {}): ServiceAction => ({
  name: 'Vacuum', icon: 'zap', color: 'blue', confirm: false, description: 'Reclaims space', ...overrides,
})

const open = (actions: ServiceAction[], fakes = fakeGateways()) =>
  render(ActionsTab, { props: { service: 'db', actions }, fakes })

describe('ActionsTab', () => {
  it('shows a button per action and runs it at once when no confirmation is asked', async () => {
    const { wrapper, gateways } = await open([action()])
    expect(wrapper.findAll('[data-testid="action"]')).toHaveLength(1)
    await button(wrapper, 'Vacuum').trigger('click')
    await flushPromises()
    expect(gateways.actions.run).toHaveBeenCalledWith('db', 'Vacuum')
    expect(wrapper.find('[data-testid="last-run"]').text()).toContain('VACUUM')
  })

  it('asks first when the action says so, and does nothing on cancel', async () => {
    const { wrapper, gateways } = await open([action({ confirm: true, name: 'Restart' })])
    await button(wrapper, 'Restart').trigger('click')
    expect(wrapper.text()).toContain('Run Restart?')
    expect(gateways.actions.run).not.toHaveBeenCalled()
    await button(wrapper, 'Cancel').trigger('click')
    expect(gateways.actions.run).not.toHaveBeenCalled()

    await button(wrapper, 'Restart').trigger('click')
    await button(wrapper, 'Run').trigger('click')
    await flushPromises()
    expect(gateways.actions.run).toHaveBeenCalledWith('db', 'Restart')
  })

  it('shows a failed run as failed', async () => {
    const fakes = fakeGateways()
    fakes.gateways.actions.run.mockResolvedValue({
      action: 'Vacuum', startedAt: '', finishedAt: '', outcome: 'failed', output: 'boom',
    })
    const { wrapper } = await open([action()], fakes)
    await button(wrapper, 'Vacuum').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="last-run"]').text()).toContain('Vacuum failed')
  })

  it('lists the earlier runs', async () => {
    const fakes = fakeGateways()
    fakes.gateways.actions.runs.mockResolvedValue([
      { action: 'Vacuum', startedAt: '2026-03-10T09:00:00Z', finishedAt: '', outcome: 'failed', output: 'x' },
    ])
    const { wrapper } = await open([action()], fakes)
    const rows = wrapper.findAll('[data-testid="run"]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.find('[data-testid="outcome"]').text()).toBe('failed')
  })

  it('reports a request that failed', async () => {
    const fakes = fakeGateways()
    fakes.gateways.actions.run.mockRejectedValue(new Error('Action Vacuum not found'))
    const { wrapper } = await open([action()], fakes)
    await button(wrapper, 'Vacuum').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="last-run"]').exists()).toBe(false)
  })
})
