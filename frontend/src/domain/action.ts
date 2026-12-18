export type ActionColor =
  | 'blue' | 'green' | 'red' | 'yellow' | 'orange' | 'indigo' | 'purple' | 'pink' | 'gray'

/** A button a service offers, from its `actions.yml`. */
export interface ServiceAction {
  name: string
  icon: string | null
  color: ActionColor
  confirm: boolean
  description: string | null
}

export interface ActionRun {
  action: string
  startedAt: string
  finishedAt: string
  outcome: 'succeeded' | 'failed'
  output: string
}

const COLORS: ActionColor[] =
  ['blue', 'green', 'red', 'yellow', 'orange', 'indigo', 'purple', 'pink', 'gray']

export function parseActionColor(value: string): ActionColor {
  return COLORS.find((c) => c === value) ?? 'blue'
}

/** Names the draft guide used that Heroicons calls something else. */
const ALIASES: Record<string, string> = {
  zap: 'bolt',
  refresh: 'arrow-path',
  database: 'circle-stack',
  cog: 'cog-6-tooth',
  settings: 'cog-6-tooth',
}

/**
 * The export name of a Heroicon (`arrow-path` is `ArrowPathIcon`). Any
 * spelling of the name works: `ArrowPath`, `arrow_path`.
 */
export function heroiconName(icon: string): string {
  const key = icon.trim().replace(/Icon$/, '')
    .replace(/([a-z0-9])([A-Z])/g, '$1-$2').replace(/_/g, '-').toLowerCase()
  const words = (ALIASES[key] ?? key).split('-').filter(Boolean)
  return words.map((w) => w[0]!.toUpperCase() + w.slice(1)).join('') + 'Icon'
}
