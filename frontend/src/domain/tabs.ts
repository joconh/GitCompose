export type TabId = 'containers' | 'secrets' | 'backups' | 'actions' | 'files' | 'diff' | 'history' | 'logs'
export interface Tab {
  id: TabId
  label: string
}

export function detailTabs(
  containers: { migrationEnabled: boolean }[],
  hasActions = false,
  /** Logs, files, secrets, diffs and actions are for operators. */
  canOperate = true,
): Tab[] {
  const backups: Tab[] = containers.some((c) => c.migrationEnabled)
    ? [{ id: 'backups', label: 'Backups' }]
    : []
  const actions: Tab[] = hasActions ? [{ id: 'actions', label: 'Actions' }] : []
  if (!canOperate) {
    return [{ id: 'containers', label: 'Containers' }, ...backups, { id: 'history', label: 'History' }]
  }
  return [
    { id: 'containers', label: 'Containers' },
    { id: 'secrets', label: 'Secrets' },
    ...backups,
    ...actions,
    { id: 'files', label: 'Files' },
    { id: 'diff', label: 'Diff' },
    { id: 'history', label: 'History' },
    { id: 'logs', label: 'Logs' },
  ]
}
