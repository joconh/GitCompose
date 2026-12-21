import type { Account, AuditEntry, AuthOptions, Credentials, Role, Who } from '../domain/account'
import type { ActionRun, ServiceAction } from '../domain/action'
import type { Backup } from '../domain/backup'
import type { Deploy } from '../domain/deploy'
import type { ComposeDiff } from '../domain/diff'
import type { Container, ContainerAction } from '../domain/container'
import type { SecretAudit, SecretFileAudit } from '../domain/secret'
import type { Service } from '../domain/service'
import type { ContainerStats } from '../domain/stats'
import type { ServiceSync, SyncPreview } from '../domain/sync'
import type { DiskUsage, PruneReport, SystemStatus } from '../domain/system'

export interface ServiceGateway {
  getStatus(): Promise<SystemStatus>
  listServices(): Promise<Service[]>
  /** By service name. Slower than the list, so it is fetched on its own. */
  listSyncStates(): Promise<Record<string, ServiceSync>>
  /** Image references with a newer digest in the registry, by service name. */
  listImageUpdates(): Promise<Record<string, string[]>>
  sync(): Promise<void>
  /** Fetches and says what a sync would do, without doing it. */
  previewSync(): Promise<SyncPreview>
  deploy(name: string): Promise<void>
  /** Deploys the files of an earlier successful deploy and holds the service there. */
  rollback(name: string, commit: string): Promise<void>
  /** Ends the pause and deploys what Git has now. */
  resume(name: string): Promise<void>
}

export interface ServiceInspector {
  listContainers(service: string): Promise<Container[]>
  getFiles(service: string): Promise<Record<string, string>>
  auditSecrets(service: string): Promise<SecretAudit[]>
  auditSecretFiles(service: string): Promise<SecretFileAudit[]>
  /** Newest first. */
  listDeploys(service: string): Promise<Deploy[]>
  /** The compose file in Git against the one last deployed. */
  getDiff(service: string): Promise<ComposeDiff>
}

export interface ContainerControl {
  perform(containerId: string, action: ContainerAction): Promise<void>
}

export interface BackupGateway {
  listBackups(service: string): Promise<Backup[]>
  deleteBackup(service: string, backup: string): Promise<void>
}

export interface ActionGateway {
  /** The actions the service defines in its `actions.yml`. */
  list(service: string): Promise<ServiceAction[]>
  /** Runs one. A command that fails resolves with the outcome `failed`. */
  run(service: string, action: string): Promise<ActionRun>
  /** Newest first. */
  runs(service: string): Promise<ActionRun[]>
}

export interface SystemGateway {
  getDiskUsage(): Promise<DiskUsage>
  /** Deleting volumes destroys data, so it is never implied. */
  prune(includeVolumes: boolean): Promise<PruneReport>
}

export interface AuthGateway {
  /** Who is signed in, or null without a session. */
  whoAmI(): Promise<Who | null>
  /** What the sign-in page offers. Needs no session. */
  options(): Promise<AuthOptions>
  login(credentials: Credentials): Promise<void>
  logout(): Promise<void>
  /** Your own password. */
  changePassword(current: string, replacement: string): Promise<void>
}

/** Administrators only. */
export interface AccountGateway {
  list(): Promise<Account[]>
  /** The password is temporary: the person must replace it when they sign in. */
  create(username: string, password: string, role: Role): Promise<Account>
  update(id: number, change: { role?: Role; disabled?: boolean }): Promise<Account>
  remove(id: number): Promise<void>
  /** A temporary password; the person is signed out and must replace it. */
  resetPassword(id: number, password: string): Promise<void>
  /** Newest first. */
  audit(): Promise<AuditEntry[]>
}

export interface Subscription {
  close(): void
}

export interface LogHandlers {
  onOpen(): void
  onData(chunk: string): void
  onError(): void
  onClose(): void
}

export interface LogStream {
  follow(containerId: string, handlers: LogHandlers): Subscription
}

export interface StatsStream {
  watch(containerId: string, onStats: (stats: ContainerStats) => void): Subscription
}

export interface Gateways {
  auth: AuthGateway
  accounts: AccountGateway
  services: ServiceGateway
  inspector: ServiceInspector
  containers: ContainerControl
  backups: BackupGateway
  actions: ActionGateway
  system: SystemGateway
  logs: LogStream
  stats: StatsStream
}
