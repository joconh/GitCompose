export type TabId = 'containers' | 'secrets' | 'backups' | 'files' | 'diff' | 'history' | 'logs'
export interface Tab {
  id: TabId
  label: string
}

export function detailTabs(containers: { migrationEnabled: boolean }[]): Tab[] {
  const backups: Tab[] = containers.some((c) => c.migrationEnabled)
    ? [{ id: 'backups', label: 'Backups' }]
    : []
  return [
    { id: 'containers', label: 'Containers' },
    { id: 'secrets', label: 'Secrets' },
    ...backups,
    { id: 'files', label: 'Files' },
    { id: 'diff', label: 'Diff' },
    { id: 'history', label: 'History' },
    { id: 'logs', label: 'Logs' },
  ]
}
