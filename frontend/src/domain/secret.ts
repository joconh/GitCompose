export interface SecretAudit {
  placeholder: string
  itemId: string
  field: string
  status: 'found' | 'missing' | 'unknown'
  error: string | null
}
