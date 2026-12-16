import { inject, type InjectionKey } from 'vue'
import type { Gateways } from '../application/ports'

export const gatewaysKey: InjectionKey<Gateways> = Symbol('gateways')

export function useGateways(): Gateways {
  const gateways = inject(gatewaysKey)
  if (!gateways) throw new Error('Gateways were not provided')
  return gateways
}
