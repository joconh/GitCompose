import { describe, it, expect } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import HistoryTab from '../components/detail/HistoryTab.vue'
import { fakeGateways, render } from './fakes'

const deploy = (overrides = {}) => ({
  commit: 'abcdef1234567890', trigger: 'sync', startedAt: '2026-03-10T09:00:00Z',
  finishedAt: '2026-03-10T09:00:42Z', outcome: 'succeeded', output: '', ...overrides,
})

const withDeploys = (deploys: unknown[]) => {
  const fakes = fakeGateways()
  fakes.gateways.inspector.listDeploys.mockResolvedValue(deploys)
  return fakes
}

describe('HistoryTab', () => {
  it('lists the deploys of the service, newest first as given', async () => {
    const fakes = withDeploys([deploy({ outcome: 'failed', trigger: 'retry' }), deploy()])
    const { wrapper, gateways } = await render(HistoryTab, { props: { service: 'web' }, fakes })
    await flushPromises()
    expect(gateways.inspector.listDeploys).toHaveBeenCalledWith('web')
    const rows = wrapper.findAll('[data-testid="deploy"]')
    expect(rows).toHaveLength(2)
    expect(rows[0]!.find('[data-testid="outcome"]').text()).toBe('failed')
    expect(rows[0]!.text()).toContain('retry')
    expect(rows[1]!.text()).toContain('abcdef1')
    expect(rows[1]!.text()).toContain('42s')
  })

  it('shows the output only for deploys that have one', async () => {
    const fakes = withDeploys([deploy({ output: 'pull access denied' }), deploy()])
    const { wrapper } = await render(HistoryTab, { props: { service: 'web' }, fakes })
    await flushPromises()
    expect(wrapper.findAll('[data-testid="output"]').map((o) => o.text())).toEqual(['pull access denied'])
  })

  it('says so when nothing was deployed yet', async () => {
    const { wrapper } = await render(HistoryTab, { props: { service: 'web' } })
    await flushPromises()
    expect(wrapper.text()).toContain('No deploys yet')
  })

  it('says so when the history cannot be loaded', async () => {
    const fakes = fakeGateways()
    fakes.gateways.inspector.listDeploys.mockRejectedValue(new Error('down'))
    const { wrapper } = await render(HistoryTab, { props: { service: 'web' }, fakes })
    await flushPromises()
    expect(wrapper.text()).toContain('Could not load the history')
  })

  describe('rolling back', () => {
    const history = () => withDeploys([
      deploy({ commit: 'ccc3333', startedAt: '2026-03-12T09:00:00Z' }),
      deploy({ commit: 'bbb2222', outcome: 'failed', startedAt: '2026-03-11T09:00:00Z' }),
      deploy({ commit: 'aaa1111', startedAt: '2026-03-10T09:00:00Z' }),
    ])

    it('offers it only on earlier successful deploys', async () => {
      const { wrapper } = await render(HistoryTab, { props: { service: 'web' }, fakes: history() })
      await flushPromises()
      const rows = wrapper.findAll('[data-testid="deploy"]')
      expect(rows[0]!.find('[data-testid="rollback"]').exists()).toBe(false)
      expect(rows[1]!.find('[data-testid="rollback"]').exists()).toBe(false)
      expect(rows[2]!.find('[data-testid="rollback"]').exists()).toBe(true)
    })

    it('asks to confirm, then rolls back and reloads', async () => {
      const fakes = history()
      const { wrapper, gateways } = await render(HistoryTab, { props: { service: 'web' }, fakes })
      await flushPromises()
      await wrapper.find('[data-testid="rollback"]').trigger('click')
      expect(gateways.services.rollback).not.toHaveBeenCalled()
      await wrapper.find('[data-testid="rollback-confirm"]').trigger('click')
      await flushPromises()
      expect(gateways.services.rollback).toHaveBeenCalledWith('web', 'aaa1111')
      expect(gateways.inspector.listDeploys).toHaveBeenCalledTimes(2)
    })

    it('can be cancelled', async () => {
      const { wrapper, gateways } = await render(HistoryTab, { props: { service: 'web' }, fakes: history() })
      await flushPromises()
      await wrapper.find('[data-testid="rollback"]').trigger('click')
      await wrapper.find('[data-testid="rollback-cancel"]').trigger('click')
      expect(wrapper.find('[data-testid="rollback-confirm"]').exists()).toBe(false)
      expect(gateways.services.rollback).not.toHaveBeenCalled()
    })
  })
})
