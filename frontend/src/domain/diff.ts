export type DiffChange = 'same' | 'added' | 'removed'

export interface DiffLine {
  change: DiffChange
  text: string
}

export interface ComposeDiff {
  /** Absent if the service was never deployed by this agent. */
  deployedCommit: string | null
  hasChanges: boolean
  lines: DiffLine[]
}

/** A change this version does not know is shown as unchanged text. */
export const parseChange = (value: string): DiffChange =>
  value === 'added' || value === 'removed' ? value : 'same'

const CONTEXT = 3

/**
 * The changed lines with a few around them, and a gap marker where lines were
 * left out, so a long file with one change stays readable.
 */
export function withContext(lines: DiffLine[]): (DiffLine | null)[] {
  const keep = lines.map((line) => line.change !== 'same')
  const near = keep.map((_, i) => {
    for (let d = -CONTEXT; d <= CONTEXT; d++) if (keep[i + d]) return true
    return false
  })
  const shown: (DiffLine | null)[] = []
  lines.forEach((line, i) => {
    if (near[i]) shown.push(line)
    else if (shown[shown.length - 1] !== null) shown.push(null)
  })
  return shown
}
