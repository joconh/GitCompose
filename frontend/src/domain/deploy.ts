export type DeployTrigger = 'sync' | 'manual' | 'retry' | 'heal' | 'rollback'
export type DeployOutcome = 'succeeded' | 'failed' | 'skipped'

export interface Deploy {
  commit: string
  trigger: DeployTrigger
  startedAt: string
  finishedAt: string
  outcome: DeployOutcome
  /** What Compose printed, with secrets already removed by the agent. */
  output: string
}

export const shortCommit = (commit: string): string => commit.slice(0, 7)

/** Whole seconds up to a minute, then minutes and seconds. */
export function formatDuration(startedAt: string, finishedAt: string): string {
  const start = new Date(startedAt).getTime()
  const end = new Date(finishedAt).getTime()
  if (Number.isNaN(start) || Number.isNaN(end) || end < start) return ''
  const seconds = Math.round((end - start) / 1000)
  if (seconds < 60) return `${seconds}s`
  return `${Math.floor(seconds / 60)}m ${seconds % 60}s`
}
