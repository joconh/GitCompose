/** The `/api/v1` adapter. Wire types are generated: `npm run api:types`. */
import type { Gateways } from '../../application/ports'
import type { Deploy } from '../../domain/deploy'
import { parseActionColor, type ActionRun } from '../../domain/action'
import { parseRole, parseSource, type Account } from '../../domain/account'
import { parseChange } from '../../domain/diff'
import { parsePlannedAction, parseSyncPolicy, parseSyncState } from '../../domain/sync'
import type { components } from './schema'

type Dto = components['schemas']

export interface HttpClient {
  get(url: string): Promise<{ data: unknown }>
  post(url: string, body?: unknown): Promise<{ data: unknown }>
  patch(url: string, body?: unknown): Promise<{ data: unknown }>
  delete(url: string): Promise<{ data: unknown }>
}

export type HttpGateways = Omit<Gateways, 'logs' | 'stats'>

interface RequestFailure {
  message?: string
  response?: { status?: number; data?: Partial<Dto['ErrorBody']> }
}

const ROOT = '/api/v1'
const segment = encodeURIComponent
const serviceUrl = (name: string) => `${ROOT}/services/${segment(name)}`

function toAccount(d: Dto['UserDto']): Account {
  return {
    id: d.id, username: d.username, role: parseRole(d.role), source: d.source === 'oidc' ? 'oidc' : 'local',
    email: d.email ?? null, disabled: d.disabled, mustChange: d.must_change,
    createdAt: d.created_at, lastLogin: d.last_login ?? null,
  }
}

function toRun(d: Dto['ActionRunDto']): ActionRun {
  return {
    action: d.action, startedAt: d.started_at, finishedAt: d.finished_at,
    outcome: d.outcome as ActionRun['outcome'], output: d.output,
  }
}

export function apiV1(http: HttpClient, onUnauthorized: () => void): HttpGateways {
  async function call<T>(request: Promise<{ data: unknown }>): Promise<T> {
    try {
      return (await request).data as T
    } catch (cause) {
      const failure = cause as RequestFailure
      if (failure.response?.status === 401) onUnauthorized()
      const message = failure.response?.data?.error?.message ?? failure.message ?? 'Request failed'
      throw new Error(message, { cause })
    }
  }

  return {
    auth: {
      async whoAmI() {
        try {
          const dto = (await http.get(`${ROOT}/session`)).data as Dto['WhoDto']
          return {
            username: dto.username, role: parseRole(dto.role),
            source: parseSource(dto.source), mustChange: dto.must_change,
          }
        } catch (cause) {
          if ((cause as RequestFailure).response?.status === 401) return null
          throw cause
        }
      },
      async options() {
        const dto = (await http.get(`${ROOT}/auth/config`)).data as Dto['AuthConfigDto']
        return { users: dto.users, passwordLogin: dto.password_login, oidcName: dto.oidc?.name ?? null }
      },
      async login(credentials) {
        // Not through `call`: wrong credentials are not a lost session.
        await http.post(`${ROOT}/session`, credentials satisfies Dto['Credentials'])
      },
      async logout() {
        await call(http.delete(`${ROOT}/session`))
      },
      async changePassword(current, replacement) {
        await call(http.post(`${ROOT}/account/password`, { current, new: replacement } satisfies Dto['PasswordChange']))
      },
    },
    accounts: {
      async list() {
        return (await call<Dto['UserDto'][]>(http.get(`${ROOT}/users`))).map(toAccount)
      },
      async create(username, password, role) {
        return toAccount(await call<Dto['UserDto']>(
          http.post(`${ROOT}/users`, { username, password, role } satisfies Dto['NewUserRequest'])))
      },
      async update(id, change) {
        return toAccount(await call<Dto['UserDto']>(
          http.patch(`${ROOT}/users/${id}`, change satisfies Dto['UserChange'])))
      },
      async remove(id) {
        await call(http.delete(`${ROOT}/users/${id}`))
      },
      async resetPassword(id, password) {
        await call(http.post(`${ROOT}/users/${id}/password`, { password } satisfies Dto['PasswordReset']))
      },
      async audit() {
        const dtos = await call<Dto['AuditDto'][]>(http.get(`${ROOT}/audit`))
        return dtos.map((e) => ({ ...e, outcome: e.outcome === 'ok' ? 'ok' : 'failed' }) as const)
      },
    },
    services: {
      async getStatus() {
        const dto = await call<Dto['StatusDto']>(http.get(`${ROOT}/status`))
        return {
          version: dto.version,
          isRunning: dto.is_running,
          lastSync: dto.last_sync ?? null,
          lastCommitHash: dto.last_commit?.hash ?? null,
          lastCommitMessage: dto.last_commit?.message ?? null,
        }
      },
      async listServices() {
        const dtos = await call<Dto['ServiceDto'][]>(http.get(`${ROOT}/services`))
        return dtos.map((s) => ({ name: s.name, status: s.status, lastUpdated: s.last_updated ?? null }))
      },
      async listSyncStates() {
        const dtos = await call<Dto['ServiceSyncDto'][]>(http.get(`${ROOT}/sync/services`))
        return Object.fromEntries(dtos.map((s) => [s.name, { state: parseSyncState(s.state), policy: parseSyncPolicy(s.policy), pausedAt: s.paused_at ?? null, secretsChanged: s.secrets_changed ?? false }]))
      },
      async listImageUpdates() {
        const dtos = await call<Dto['ImageUpdateDto'][]>(http.get(`${ROOT}/images/updates`))
        return Object.fromEntries(dtos.map((u) => [u.service, u.images]))
      },
      async sync() {
        await call(http.post(`${ROOT}/sync`))
      },
      async previewSync() {
        const dto = await call<Dto['SyncPreviewDto']>(http.post(`${ROOT}/sync/preview`))
        return {
          upToDate: dto.up_to_date,
          from: dto.from ?? null,
          to: dto.to ?? null,
          rewritten: dto.rewritten,
          services: dto.services.map((s) => ({ name: s.name, action: parsePlannedAction(s.action), files: s.files })),
        }
      },
      async deploy(name) {
        await call(http.post(`${serviceUrl(name)}/deployments`))
      },
      async rollback(name, commit) {
        await call(http.post(`${serviceUrl(name)}/rollback`, { commit }))
      },
      async resume(name) {
        await call(http.post(`${serviceUrl(name)}/resume`))
      },
    },
    inspector: {
      async listContainers(service) {
        const dtos = await call<Dto['ContainerDto'][]>(http.get(`${serviceUrl(service)}/containers`))
        return dtos.map((c) => ({
          id: c.id, name: c.name, status: c.status, state: c.state, uptime: c.uptime,
          image: c.image, ports: c.ports, migrationEnabled: c.migration_enabled,
        }))
      },
      getFiles(service) {
        return call(http.get(`${serviceUrl(service)}/files`))
      },
      async listDeploys(service) {
        const dtos = await call<Dto['DeployDto'][]>(http.get(`${serviceUrl(service)}/deploys`))
        return dtos.map((d) => ({
          commit: d.commit, trigger: d.trigger as Deploy['trigger'], startedAt: d.started_at,
          finishedAt: d.finished_at, outcome: d.outcome as Deploy['outcome'], output: d.output,
        }))
      },
      async getDiff(service) {
        const dto = await call<Dto['DiffDto']>(http.get(`${serviceUrl(service)}/diff`))
        return {
          deployedCommit: dto.deployed_commit ?? null,
          hasChanges: dto.has_changes,
          lines: dto.lines.map((l) => ({ change: parseChange(l.change), text: l.text })),
        }
      },
      async auditSecrets(service) {
        const dtos = await call<Dto['SecretDto'][]>(http.get(`${serviceUrl(service)}/secrets`))
        return dtos.map((s) => ({
          placeholder: s.placeholder, itemId: s.item_id, field: s.field,
          status: s.status, error: s.error ?? null,
        }))
      },
      async auditSecretFiles(service) {
        const dtos = await call<Dto['SecretFileDto'][]>(http.get(`${serviceUrl(service)}/secrets/files`))
        return dtos.map((f) => ({ file: f.file, variables: f.variables, error: f.error ?? null }))
      },
    },
    containers: {
      async perform(containerId, action) {
        await call(http.post(`${ROOT}/containers/${segment(containerId)}/${action}`))
      },
    },
    backups: {
      listBackups(service) {
        return call<Dto['BackupDto'][]>(http.get(`${serviceUrl(service)}/backups`))
      },
      async deleteBackup(service, backup) {
        await call(http.delete(`${serviceUrl(service)}/backups/${segment(backup)}`))
      },
    },
    actions: {
      async list(service) {
        const dtos = await call<Dto['ActionDto'][]>(http.get(`${serviceUrl(service)}/actions`))
        return dtos.map((d) => ({
          name: d.name, icon: d.icon ?? null, color: parseActionColor(d.color),
          confirm: d.confirm, description: d.description ?? null,
        }))
      },
      async run(service, action) {
        return toRun(await call<Dto['ActionRunDto']>(
          http.post(`${serviceUrl(service)}/actions/${segment(action)}`)))
      },
      async runs(service) {
        const dtos = await call<Dto['ActionRunDto'][]>(
          http.get(`${serviceUrl(service)}/actions/runs`))
        return dtos.map(toRun)
      },
    },
    system: {
      getDiskUsage() {
        return call<Dto['DiskUsageDto']>(http.get(`${ROOT}/system/usage`))
      },
      async prune(includeVolumes) {
        const body: Dto['PruneRequest'] = { include_volumes: includeVolumes }
        const dto = await call<Dto['PruneDto']>(http.post(`${ROOT}/system/prune`, body))
        return {
          reclaimedBytes: dto.reclaimed_bytes,
          deletedImages: dto.deleted_images,
          deletedContainers: dto.deleted_containers,
          deletedNetworks: dto.deleted_networks,
          deletedVolumes: dto.deleted_volumes,
          buildCacheBytes: dto.build_cache_bytes,
        }
      },
    },
  }
}
