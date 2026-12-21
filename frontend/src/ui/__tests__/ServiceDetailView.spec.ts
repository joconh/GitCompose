import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import ServiceDetailView from '../views/ServiceDetailView.vue'
import { useNotificationStore } from '../stores/notifications'
import { aContainer, button, fakeGateways, render } from './fakes'

const terminal = vi.hoisted(() => ({
  loadAddon: vi.fn(), open: vi.fn(), clear: vi.fn(), write: vi.fn(), writeln: vi.fn(), dispose: vi.fn(),
}))
// Called with `new`, so the implementations must be functions, not arrows.
vi.mock('xterm', () => ({ Terminal: vi.fn(function () { return terminal }) }))
vi.mock('@xterm/addon-fit', () => ({ FitAddon: vi.fn(function () { return { fit: vi.fn() } }) }))
vi.mock('@guolao/vue-monaco-editor', () => ({
  VueMonacoEditor: { props: ['value', 'language'], template: '<pre>{{ language }}|{{ value }}</pre>' },
}))

const path = '/service/web'

describe('ServiceDetailView', () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    vi.clearAllMocks()
  })
  afterEach(() => vi.useRealTimers())

  it('shows the containers and an explicit unhealthy badge', async () => {
    const { wrapper } = await render(ServiceDetailView, { path })
    expect(wrapper.text()).toContain('web-1')
    expect(wrapper.text()).toContain('RUNNING (UNHEALTHY)')
  })

  it('polls containers every 3 seconds until unmounted', async () => {
    const { wrapper, gateways } = await render(ServiceDetailView, { path })
    await vi.advanceTimersByTimeAsync(3000)
    expect(gateways.inspector.listContainers).toHaveBeenCalledTimes(2)
    wrapper.unmount()
    await vi.advanceTimersByTimeAsync(9000)
    expect(gateways.inspector.listContainers).toHaveBeenCalledTimes(2)
  })

  it('performs a container action and refreshes 2 seconds later', async () => {
    const { wrapper, gateways } = await render(ServiceDetailView, { path })
    await button(wrapper, 'Restart').trigger('click')
    await flushPromises()
    expect(gateways.containers.perform).toHaveBeenCalledWith('abc', 'restart')
    expect(wrapper.text()).toContain('restart...')
    await vi.advanceTimersByTimeAsync(2000)
    expect(wrapper.text()).not.toContain('restart...')
  })

  it('reports a failed container action', async () => {
    const fakes = fakeGateways()
    fakes.gateways.containers.perform.mockRejectedValue(new Error('boom'))
    const { wrapper } = await render(ServiceDetailView, { path, fakes })
    await button(wrapper, 'Stop').trigger('click')
    await flushPromises()
    expect(useNotificationStore().messages[0]?.text).toBe('Failed to stop container')
  })

  it('shows live stats for running containers', async () => {
    const { wrapper, statsListeners } = await render(ServiceDetailView, { path })
    statsListeners[0]!({ cpu: 12.5, memory: 2048, memoryLimit: 4096 })
    await flushPromises()
    expect(wrapper.text()).toContain('12.5%')
    expect(wrapper.text()).toContain('2 KB')
  })

  it('does not stream stats for stopped containers', async () => {
    const fakes = fakeGateways()
    fakes.gateways.inspector.listContainers.mockResolvedValue([aContainer({ state: 'exited' })])
    const { wrapper, gateways } = await render(ServiceDetailView, { path, fakes })
    expect(gateways.stats.watch).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('Offline')
  })

  it('audits secrets when the tab opens', async () => {
    const fakes = fakeGateways()
    fakes.gateways.inspector.auditSecrets.mockResolvedValue([
      { placeholder: '<bw:a:b>', itemId: 'a', field: 'b', status: 'missing', error: 'Not found' },
    ])
    const { wrapper } = await render(ServiceDetailView, { path, fakes })
    expect(fakes.gateways.inspector.auditSecrets).not.toHaveBeenCalled()
    await button(wrapper, 'Secrets').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Missing')
    expect(wrapper.text()).toContain('Not found')
  })

  it('lists the encrypted files with what they hold and what is unused', async () => {
    const fakes = fakeGateways()
    fakes.gateways.inspector.auditSecretFiles.mockResolvedValue([
      { file: 'app.sops.env', variables: [{ name: 'API_KEY', used: true }, { name: 'LEFTOVER', used: false }], error: null },
      { file: 'bad.sops.env', variables: [], error: 'Failed to get the data key' },
    ])
    const { wrapper } = await render(ServiceDetailView, { path, fakes })
    await button(wrapper, 'Secrets').trigger('click')
    await flushPromises()
    const text = wrapper.text()
    expect(text).toContain('app.sops.env')
    expect(text).toContain('Decrypts')
    expect(text).toContain('LEFTOVER')
    expect(text).toContain('Not used')
    expect(text).toContain('Cannot decrypt')
    expect(text).toContain('Failed to get the data key')
    expect(text).not.toContain('No secrets detected')
  })

  it('still shows the vault secrets when the encrypted files cannot be read', async () => {
    const fakes = fakeGateways()
    fakes.gateways.inspector.auditSecrets.mockResolvedValue([
      { placeholder: '<bw:a:b>', itemId: 'a', field: 'b', status: 'found', error: null },
    ])
    fakes.gateways.inspector.auditSecretFiles.mockRejectedValue(new Error('boom'))
    const { wrapper } = await render(ServiceDetailView, { path, fakes })
    await button(wrapper, 'Secrets').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Found')
  })

  it('has an Actions tab only when the service defines actions', async () => {
    const { wrapper: without } = await render(ServiceDetailView, { path })
    expect(without.findAll('button').some((b) => b.text() === 'Actions')).toBe(false)

    const fakes = fakeGateways()
    fakes.gateways.actions.list.mockResolvedValue([
      { name: 'Vacuum', icon: null, color: 'blue', confirm: false, description: null },
    ])
    const { wrapper, gateways } = await render(ServiceDetailView, { path, fakes })
    await button(wrapper, 'Actions').trigger('click')
    await button(wrapper, 'Vacuum').trigger('click')
    await flushPromises()
    expect(gateways.actions.run).toHaveBeenCalledWith('web', 'Vacuum')
  })

  it('deletes a backup after confirmation', async () => {
    const fakes = fakeGateways()
    fakes.gateways.inspector.listContainers.mockResolvedValue([aContainer({ migrationEnabled: true })])
    const { wrapper, gateways } = await render(ServiceDetailView, { path, fakes })
    await button(wrapper, 'Backups').trigger('click')
    await flushPromises()
    await button(wrapper, 'Delete Backup').trigger('click')
    expect(gateways.backups.deleteBackup).not.toHaveBeenCalled()
    await wrapper.findAll('button').find((b) => b.text() === 'Delete')!.trigger('click')
    await flushPromises()
    expect(gateways.backups.deleteBackup).toHaveBeenCalledWith('web', 'data_bkp_1')
    expect(wrapper.text()).toContain('No backups found.')
  })

  it('shows files with their language', async () => {
    const { wrapper } = await render(ServiceDetailView, { path })
    await button(wrapper, 'Files').trigger('click')
    await flushPromises()
    expect(wrapper.find('pre').text()).toBe('yaml|services: {}')
    await button(wrapper, '.env').trigger('click')
    expect(wrapper.find('pre').text()).toBe('plaintext|A=1')
  })

  it('follows logs once and stops when leaving the tab', async () => {
    const { wrapper, gateways, logHandlers, subscription } = await render(ServiceDetailView, { path })
    await button(wrapper, 'Logs').trigger('click')
    await flushPromises()
    expect(gateways.logs.follow).toHaveBeenCalledTimes(1)
    logHandlers[0]!.onData('hello')
    expect(terminal.write).toHaveBeenCalledWith('hello')
    subscription.close.mockClear()
    await button(wrapper, 'Containers').trigger('click')
    expect(subscription.close).toHaveBeenCalled()
    expect(terminal.dispose).toHaveBeenCalled()
  })

  it('shows where a paused service is held and resumes it', async () => {
    const fakes = fakeGateways()
    fakes.gateways.services.listSyncStates.mockResolvedValue({
      web: { state: 'out_of_sync', policy: 'automatic', pausedAt: 'abcdef1234567890', secretsChanged: false },
    })
    const { wrapper, gateways } = await render(ServiceDetailView, { path, fakes })
    await flushPromises()
    expect(wrapper.find('[data-testid="paused"]').text()).toBe('Paused at abcdef1')
    await button(wrapper, 'Resume').trigger('click')
    await flushPromises()
    expect(gateways.services.resume).toHaveBeenCalledWith('web')
  })

  it('has no Resume button when the service is not paused', async () => {
    const { wrapper } = await render(ServiceDetailView, { path })
    await flushPromises()
    expect(wrapper.text()).not.toContain('Resume')
  })
})
