import { describe, it, expect, vi } from 'vitest'
import { webSocketStreams, type Socket } from '../streams'

function setup(protocol = 'http:') {
  const socket: Socket = { onopen: null, onmessage: null, onerror: null, onclose: null, close: vi.fn() }
  const open = vi.fn().mockReturnValue(socket)
  const streams = webSocketStreams({ protocol, host: 'box:8000' }, open)
  return { socket, open, streams }
}
const handlers = () => ({ onOpen: vi.fn(), onData: vi.fn(), onError: vi.fn(), onClose: vi.fn() })

describe('WebSocket streams', () => {
  it('follows logs and forwards every event', () => {
    const { socket, open, streams } = setup()
    const h = handlers()
    streams.logs.follow('abc', h)
    socket.onopen?.()
    socket.onmessage?.({ data: 'line' })
    socket.onerror?.()
    socket.onclose?.()
    expect(open).toHaveBeenCalledWith('ws://box:8000/api/v1/containers/abc/logs')
    expect(h.onOpen).toHaveBeenCalled()
    expect(h.onData).toHaveBeenCalledWith('line')
    expect(h.onError).toHaveBeenCalled()
    expect(h.onClose).toHaveBeenCalled()
  })

  it('uses wss on https pages', () => {
    const { open, streams } = setup('https:')
    streams.stats.watch('abc', vi.fn())
    expect(open).toHaveBeenCalledWith('wss://box:8000/api/v1/containers/abc/stats')
  })

  it('parses stats and ignores malformed messages', () => {
    const { socket, streams } = setup()
    const onStats = vi.fn()
    streams.stats.watch('abc', onStats)
    socket.onmessage?.({ data: '{"cpu":1.5,"memory":2,"memory_limit":3}' })
    socket.onmessage?.({ data: 'nonsense' })
    expect(onStats.mock.calls).toEqual([[{ cpu: 1.5, memory: 2, memoryLimit: 3 }]])
  })

  it('stops delivering events once closed', () => {
    const { socket, streams } = setup()
    const h = handlers()
    streams.logs.follow('abc', h).close()
    expect(socket.close).toHaveBeenCalled()
    socket.onmessage?.({ data: 'late' })
    socket.onclose?.()
    expect(h.onData).not.toHaveBeenCalled()
  })
})
