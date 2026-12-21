/** An encrypted (SOPS) file of a service. Names only, never values. */
export interface SecretFileAudit {
  file: string
  variables: { name: string; used: boolean }[]
  error: string | null
}

export interface SecretAudit {
  placeholder: string
  itemId: string
  field: string
  status: 'found' | 'missing' | 'unknown'
  error: string | null
}
