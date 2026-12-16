import type { LogStream, StatsStream, Subscription } from '../../application/ports'

/** The part of `WebSocket` the adapter relies on. */
export interface Socket {
  onopen: (() => void) | null
  onmessage: ((event: { data: string }) => void) | null
  onerror: (() => void) | null
  onclose: (() => void) | null
  close(): void
}

type Handlers = Pick<Socket, 'onopen' | 'onmessage' | 'onerror' | 'onclose'>

export function webSocketStreams(
  location: { protocol: string; host: string },
  open: (url: string) => Socket,
): { logs: LogStream; stats: StatsStream } {
  const scheme = location.protocol === 'https:' ? 'wss:' : 'ws:'

  function subscribe(path: string, handlers: Partial<Handlers>): Subscription {
    const socket = open(`${scheme}//${location.host}/api/v1/containers/${path}`)
    Object.assign(socket, handlers)
    return {
      close() {
        // Detach first so a replaced stream cannot write into its successor.
        socket.onopen = socket.onmessage = socket.onerror = socket.onclose = null
        socket.close()
      },
    }
  }

  return {
    logs: {
      follow: (containerId, handlers) =>
        subscribe(`${encodeURIComponent(containerId)}/logs`, {
          onopen: () => handlers.onOpen(),
          onmessage: (event) => handlers.onData(event.data),
          onerror: () => handlers.onError(),
          onclose: () => handlers.onClose(),
        }),
    },
    stats: {
      watch: (containerId, onStats) =>
        subscribe(`${encodeURIComponent(containerId)}/stats`, {
          onmessage: (event) => {
            let data: { cpu: number; memory: number; memory_limit: number }
            try {
              data = JSON.parse(event.data)
            } catch {
              return
            }
            onStats({ cpu: data.cpu, memory: data.memory, memoryLimit: data.memory_limit })
          },
        }),
    },
  }
}
