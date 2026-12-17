import { describe, it, expect } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import DiffTab from '../components/detail/DiffTab.vue'
import { button, fakeGateways, render } from './fakes'

const line = (change: string, text: string) => ({ change, text })

const withDiff = (diff: unknown) => {
  const fakes = fakeGateways()
  fakes.gateways.inspector.getDiff.mockResolvedValue(diff)
  return fakes
}

const props = { service: 'web' }

describe('DiffTab', () => {
  it('shows removed and added lines and the commit it compares with', async () => {
    const fakes = withDiff({
      deployedCommit: 'abcdef1234567', hasChanges: true,
      lines: [line('same', 'services:'), line('removed', '  image: nginx:1'), line('added', '  image: nginx:2')],
    })
    const { wrapper, gateways } = await render(DiffTab, { props, fakes })
    await flushPromises()
    expect(gateways.inspector.getDiff).toHaveBeenCalledWith('web')
    expect(wrapper.find('[data-testid="removed"]').text()).toBe('-   image: nginx:1')
    expect(wrapper.find('[data-testid="added"]').text()).toBe('+   image: nginx:2')
    expect(wrapper.find('[data-testid="commit"]').text()).toBe('abcdef1')
  })

  it('says so when the file matches the last deploy', async () => {
    const fakes = withDiff({ deployedCommit: 'abc', hasChanges: false, lines: [line('same', 'a')] })
    const { wrapper } = await render(DiffTab, { props, fakes })
    await flushPromises()
    expect(wrapper.find('[data-testid="no-changes"]').exists()).toBe(true)
  })

  it('says so when there was no deploy to compare with', async () => {
    const { wrapper } = await render(DiffTab, { props })
    await flushPromises()
    expect(wrapper.text()).toContain('Not deployed by this agent yet')
  })

  it('folds the unchanged lines far from a change until asked for the whole file', async () => {
    const same = Array.from({ length: 12 }, (_, i) => line('same', `l${i}`))
    const fakes = withDiff({ deployedCommit: 'abc', hasChanges: true, lines: [...same, line('added', 'x')] })
    const { wrapper } = await render(DiffTab, { props, fakes })
    await flushPromises()
    expect(wrapper.find('[data-testid="gap"]').exists()).toBe(true)
    expect(wrapper.text()).not.toContain('l0')
    await button(wrapper, 'Show the whole file').trigger('click')
    expect(wrapper.text()).toContain('l0')
    expect(wrapper.find('[data-testid="gap"]').exists()).toBe(false)
  })

  it('says so when the diff cannot be loaded', async () => {
    const fakes = fakeGateways()
    fakes.gateways.inspector.getDiff.mockRejectedValue(new Error('down'))
    const { wrapper } = await render(DiffTab, { props, fakes })
    await flushPromises()
    expect(wrapper.text()).toContain('Could not load the diff')
  })
})
