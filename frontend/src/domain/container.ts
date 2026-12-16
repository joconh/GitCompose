export type ContainerAction = 'start' | 'stop' | 'restart'

export interface Container {
  id: string
  name: string
  status: string
  state: string
  uptime: string
  image: string
  ports: string
  migrationEnabled: boolean
}
