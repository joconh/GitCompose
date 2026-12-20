/** What a person may do, from least to most. */
export type Role = 'viewer' | 'operator' | 'admin'

const order: Role[] = ['viewer', 'operator', 'admin']

export const roles: readonly Role[] = order

/** A role this version does not know is the least one: nothing is shown that it should not. */
export function parseRole(value: string): Role {
  return order.includes(value as Role) ? (value as Role) : 'viewer'
}

/** Whether `role` can do what `needed` allows. */
export const atLeast = (role: Role, needed: Role): boolean => order.indexOf(role) >= order.indexOf(needed)

export const roleLabel = (role: Role): string => ({ viewer: 'Viewer', operator: 'Operator', admin: 'Admin' })[role]

export type Source = 'token' | 'local' | 'oidc'

/** Who is signed in. */
export interface Who {
  username: string
  role: Role
  source: Source
  /** The password was set by an administrator and has to be replaced first. */
  mustChange: boolean
}

export function parseSource(value: string): Source {
  return value === 'local' || value === 'oidc' ? value : 'token'
}

/** What the sign-in page offers. */
export interface AuthOptions {
  /** Accounts exist as a feature: the username and password form can be shown. */
  users: boolean
  passwordLogin: boolean
  /** The name on the "Sign in with" button, if OIDC is on. */
  oidcName: string | null
}

export type Credentials = { token: string } | { username: string; password: string }

export interface Account {
  id: number
  username: string
  role: Role
  source: 'local' | 'oidc'
  email: string | null
  disabled: boolean
  mustChange: boolean
  createdAt: string
  lastLogin: string | null
}

export interface AuditEntry {
  at: string
  actor: string
  /** For example `POST /services/{name}/deployments`. */
  action: string
  target: string
  outcome: 'ok' | 'failed'
}

export const MIN_PASSWORD = 12
