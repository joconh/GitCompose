import { describe, it, expect, vi } from 'vitest'
import { apiV1 } from '../apiV1'

const client = (data: unknown = {}) => ({
  get: vi.fn().mockResolvedValue({ data }),
  post: vi.fn().mockResolvedValue({ data }),
  patch: vi.fn().mockResolvedValue({ data }),
  delete: vi.fn().mockResolvedValue({ data }),
})
const api = (http = client(), onUnauthorized = vi.fn()) => apiV1(http, onUnauthorized)
const rejected = (status: number, message: string) =>
  ({ message: 'Request failed', response: { status, data: { error: { code: 'x', message } } } })

describe('API v1 adapter', () => {
  it('maps the status', async () => {
    const http = client({ version: '1.1.0', is_running: true, last_sync: 't', last_commit: { hash: 'abc', message: 'm' } })
    await expect(api(http).services.getStatus()).resolves.toEqual(
      { version: '1.1.0', isRunning: true, lastSync: 't', lastCommitHash: 'abc', lastCommitMessage: 'm' })
    expect(http.get).toHaveBeenCalledWith('/api/v1/status')
  })

  it('maps a status before the first sync', async () => {
    await expect(api(client({ version: '1.1.0', is_running: false })).services.getStatus()).resolves.toEqual(
      { version: '1.1.0', isRunning: false, lastSync: null, lastCommitHash: null, lastCommitMessage: null })
  })

  it('maps the sync states by service and shows a state it does not know as unknown', async () => {
    const http = client([{ name: 'web', state: 'out_of_sync', policy: 'manual', paused_at: null }, { name: 'db', state: 'brand_new', policy: 'later', paused_at: null }])
    await expect(api(http).services.listSyncStates()).resolves.toEqual({
      web: { state: 'out_of_sync', policy: 'manual', pausedAt: null, secretsChanged: false },
      db: { state: 'unknown', policy: 'manual', pausedAt: null, secretsChanged: false },
    })
    expect(http.get).toHaveBeenCalledWith('/api/v1/sync/services')
  })

  it('previews a sync and shows an action it does not know as unknown', async () => {
    const http = client({
      up_to_date: false,
      from: { hash: 'a', message: 'm' },
      to: { hash: 'b', message: 'n' },
      rewritten: false,
      services: [{ name: 'web', action: 'recreate', files: ['web/f'] }, { name: 'x', action: 'teleport', files: [] }],
    })
    await expect(api(http).services.previewSync()).resolves.toEqual({
      upToDate: false,
      from: { hash: 'a', message: 'm' },
      to: { hash: 'b', message: 'n' },
      rewritten: false,
      services: [{ name: 'web', action: 'recreate', files: ['web/f'] }, { name: 'x', action: 'unknown', files: [] }],
    })
    expect(http.post).toHaveBeenCalledWith('/api/v1/sync/preview')
  })

  it('maps a preview with nothing new', async () => {
    await expect(api(client({ up_to_date: true, rewritten: false, services: [] })).services.previewSync())
      .resolves.toEqual({ upToDate: true, from: null, to: null, rewritten: false, services: [] })
  })

  it('rolls a service back to a commit and resumes it', async () => {
    const http = client()
    await api(http).services.rollback('web', 'c1')
    expect(http.post).toHaveBeenCalledWith('/api/v1/services/web/rollback', { commit: 'c1' })
    await api(http).services.resume('web')
    expect(http.post).toHaveBeenCalledWith('/api/v1/services/web/resume')
  })

  it('maps the commit a service is paused at', async () => {
    const http = client([{ name: 'web', state: 'synced', policy: 'automatic', paused_at: 'c1', secrets_changed: true },
      { name: 'db', state: 'synced', policy: 'automatic', paused_at: null }])
    const states = await api(http).services.listSyncStates()
    expect(states.web!.pausedAt).toBe('c1')
    expect(states.db!.pausedAt).toBeNull()
  })

  it('maps the flag for a changed secret', async () => {
    const http = client([{ name: 'web', state: 'out_of_sync', policy: 'automatic', paused_at: null, secrets_changed: true }])
    expect((await api(http).services.listSyncStates()).web!.secretsChanged).toBe(true)
  })

  it('maps the services that have a newer image', async () => {
    const http = client([{ service: 'web', images: ['nginx:1', 'redis:7'] }])
    await expect(api(http).services.listImageUpdates()).resolves.toEqual({ web: ['nginx:1', 'redis:7'] })
    expect(http.get).toHaveBeenCalledWith('/api/v1/images/updates')
  })

  it('maps the deploys of a service', async () => {
    const http = client([{ commit: 'abc', trigger: 'manual', started_at: 's', finished_at: 'f',
      outcome: 'failed', output: 'boom' }])
    await expect(api(http).inspector.listDeploys('a b')).resolves.toEqual([
      { commit: 'abc', trigger: 'manual', startedAt: 's', finishedAt: 'f', outcome: 'failed', output: 'boom' }])
    expect(http.get).toHaveBeenCalledWith('/api/v1/services/a%20b/deploys')
  })

  it('maps the diff and shows an unknown change as unchanged', async () => {
    const http = client({ deployed_commit: 'abc', has_changes: true,
      lines: [{ change: 'added', text: 'a' }, { change: 'moved', text: 'b' }] })
    await expect(api(http).inspector.getDiff('web')).resolves.toEqual({
      deployedCommit: 'abc', hasChanges: true,
      lines: [{ change: 'added', text: 'a' }, { change: 'same', text: 'b' }] })
    expect(http.get).toHaveBeenCalledWith('/api/v1/services/web/diff')
    await expect(api(client({ has_changes: false, lines: [] })).inspector.getDiff('web'))
      .resolves.toMatchObject({ deployedCommit: null })
  })

  it('maps services, containers and secrets', async () => {
    await expect(api(client([{ name: 'web', status: 'running' }])).services.listServices())
      .resolves.toEqual([{ name: 'web', status: 'running', lastUpdated: null }])

    const http = client([{ id: '1', name: 'c', status: 'healthy', state: 'running', uptime: '1m',
      image: 'i', ports: '', created: '', migration_enabled: true }])
    const [container] = await api(http).inspector.listContainers('a b')
    expect(container?.migrationEnabled).toBe(true)
    expect(http.get).toHaveBeenCalledWith('/api/v1/services/a%20b/containers')

    await expect(api(client([{ placeholder: '<bw:a:b>', item_id: 'a', field: 'b', status: 'found' }]))
      .inspector.auditSecrets('web')).resolves.toEqual(
      [{ placeholder: '<bw:a:b>', itemId: 'a', field: 'b', status: 'found', error: null }])
  })

  it('reads the encrypted files of a service', async () => {
    const http = client([{ file: 'a.sops.env', variables: [{ name: 'K', used: false }] }])
    await expect(api(http).inspector.auditSecretFiles('web')).resolves.toEqual(
      [{ file: 'a.sops.env', variables: [{ name: 'K', used: false }], error: null }])
    expect(http.get).toHaveBeenCalledWith('/api/v1/services/web/secrets/files')
  })

  it('uses the v1 routes for changes', async () => {
    const http = client()
    const gateways = api(http)
    await gateways.services.sync()
    await gateways.services.deploy('web')
    await gateways.containers.perform('abc', 'restart')
    await gateways.backups.deleteBackup('web', 'data_bkp_1')
    await gateways.auth.login({ token: 't' })
    await gateways.auth.logout()
    expect(http.post.mock.calls).toEqual([
      ['/api/v1/sync'],
      ['/api/v1/services/web/deployments'],
      ['/api/v1/containers/abc/restart'],
      ['/api/v1/session', { token: 't' }],
    ])
    expect(http.delete.mock.calls).toEqual(
      [['/api/v1/services/web/backups/data_bkp_1'], ['/api/v1/session']])
  })

  it('maps the actions of a service and runs one by its name', async () => {
    const list = await api(client([
      { name: 'Vacuum (full)', icon: null, color: 'orange', confirm: true, description: null },
    ])).actions.list('db')
    expect(list).toEqual([
      { name: 'Vacuum (full)', icon: null, color: 'orange', confirm: true, description: null },
    ])

    const http = client({ action: 'A b', started_at: 's', finished_at: 'f', outcome: 'failed', output: 'o' })
    await expect(api(http).actions.run('db', 'A b')).resolves.toEqual(
      { action: 'A b', startedAt: 's', finishedAt: 'f', outcome: 'failed', output: 'o' })
    expect(http.post.mock.calls).toEqual([['/api/v1/services/db/actions/A%20b']])
  })

  it('maps disk usage and prune, passing the volume choice', async () => {
    const usage = { images: { count: 1, bytes: 2 }, containers: { count: 0, bytes: 0 }, volumes: { count: 0, bytes: 0 } }
    await expect(api(client(usage)).system.getDiskUsage()).resolves.toEqual(usage)

    const http = client({ reclaimed_bytes: 9, deleted_images: 2, deleted_containers: 0,
      deleted_networks: 1, deleted_volumes: 0, build_cache_bytes: 3 })
    await expect(api(http).system.prune(true)).resolves.toEqual({
      reclaimedBytes: 9, deletedImages: 2, deletedContainers: 0,
      deletedNetworks: 1, deletedVolumes: 0, buildCacheBytes: 3,
    })
    expect(http.post).toHaveBeenCalledWith('/api/v1/system/prune', { include_volumes: true })
  })

  it('surfaces the server message and reports a lost session', async () => {
    const http = client()
    const onUnauthorized = vi.fn()
    http.post.mockRejectedValue(rejected(502, 'compose failed'))
    await expect(api(http, onUnauthorized).services.deploy('web')).rejects.toThrow('compose failed')
    expect(onUnauthorized).not.toHaveBeenCalled()

    http.get.mockRejectedValue(rejected(401, 'Authentication required'))
    await expect(api(http, onUnauthorized).services.listServices()).rejects.toThrow()
    expect(onUnauthorized).toHaveBeenCalled()
  })

  it('says who is signed in, and null without a session', async () => {
    const http = client({ username: 'ana', role: 'operator', source: 'oidc', must_change: false })
    await expect(api(http).auth.whoAmI()).resolves.toEqual(
      { username: 'ana', role: 'operator', source: 'oidc', mustChange: false })
    expect(http.get).toHaveBeenCalledWith('/api/v1/session')
    const lost = client()
    const onUnauthorized = vi.fn()
    lost.get.mockRejectedValue(rejected(401, 'no'))
    await expect(api(lost, onUnauthorized).auth.whoAmI()).resolves.toBeNull()
    // Asking is not losing a session.
    expect(onUnauthorized).not.toHaveBeenCalled()
  })

  it('shows a role it does not know as the least one', async () => {
    const http = client({ username: 'x', role: 'root', source: 'ldap', must_change: true })
    await expect(api(http).auth.whoAmI()).resolves.toEqual(
      { username: 'x', role: 'viewer', source: 'token', mustChange: true })
  })

  it('reads what the sign-in page offers', async () => {
    const http = client({ users: true, password_login: false, oidc: { name: 'Acme SSO' } })
    await expect(api(http).auth.options()).resolves.toEqual(
      { users: true, passwordLogin: false, oidcName: 'Acme SSO' })
    expect(http.get).toHaveBeenCalledWith('/api/v1/auth/config')
    await expect(api(client({ users: false, password_login: false, oidc: null })).auth.options())
      .resolves.toEqual({ users: false, passwordLogin: false, oidcName: null })
  })

  it('signs in with a username and password, and changes a password', async () => {
    const http = client()
    await api(http).auth.login({ username: 'ana', password: 'p' })
    await api(http).auth.changePassword('old', 'new')
    expect(http.post.mock.calls).toEqual([
      ['/api/v1/session', { username: 'ana', password: 'p' }],
      ['/api/v1/account/password', { current: 'old', new: 'new' }],
    ])
  })

  it('manages users and reads the audit log', async () => {
    const user = { id: 3, username: 'ana', role: 'admin', source: 'oidc', email: 'a@x', disabled: false,
      must_change: false, created_at: 't', last_login: null }
    const http = client(user)
    const accounts = api(http).accounts
    await expect(accounts.create('ana', 'pw', 'admin')).resolves.toEqual({
      id: 3, username: 'ana', role: 'admin', source: 'oidc', email: 'a@x', disabled: false,
      mustChange: false, createdAt: 't', lastLogin: null })
    await accounts.update(3, { role: 'viewer' })
    await accounts.resetPassword(3, 'temporary')
    await accounts.remove(3)
    expect(http.post.mock.calls).toEqual([
      ['/api/v1/users', { username: 'ana', password: 'pw', role: 'admin' }],
      ['/api/v1/users/3/password', { password: 'temporary' }],
    ])
    expect(http.patch.mock.calls).toEqual([['/api/v1/users/3', { role: 'viewer' }]])
    expect(http.delete.mock.calls).toEqual([['/api/v1/users/3']])

    const log = client([{ at: 't', actor: 'ana', action: 'POST /sync', target: '/sync', outcome: 'ok' },
      { at: 't', actor: 'ana', action: 'POST /x', target: '/x', outcome: 'weird' }])
    const entries = await api(log).accounts.audit()
    expect(entries.map((e) => e.outcome)).toEqual(['ok', 'failed'])
    expect(log.get).toHaveBeenCalledWith('/api/v1/audit')
  })
})
