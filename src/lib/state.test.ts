import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { DeviceStatus } from './types'
import { DEFAULT_MACHINE } from './types'

const h = vi.hoisted(() => ({
  onStatus: null as ((e: { payload: unknown }) => void) | null,
  statusReplies: [] as Array<(s: unknown) => void>,
}))

vi.mock('@tauri-apps/api/event', () => ({
  listen: async (_name: string, cb: (e: { payload: unknown }) => void) => {
    h.onStatus = cb
    return () => {}
  },
}))
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string) => {
    if (cmd === 'get_machine') return Promise.resolve({ ...DEFAULT_MACHINE })
    if (cmd === 'get_presets') return Promise.resolve([])
    if (cmd === 'device_status') return new Promise((r) => h.statusReplies.push(r))
    return Promise.reject(new Error(cmd))
  },
}))

import { app, initState } from './state.svelte'

const status = (connected: boolean, watchdog: boolean): DeviceStatus => ({
  connected,
  watchdog,
  activity: { kind: 'Idle' },
  message: null,
  profile: 'tbk-dpss',
})

const flush = async () => {
  for (let i = 0; i < 10; i++) await Promise.resolve()
}

describe('initState device status', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('keeps a newer status event over the initial poll, then re-polls after ~3 s', async () => {
    const done = initState()
    await flush()
    expect(h.statusReplies.length).toBe(1)
    // A status event arrives while the initial device_status call is in flight.
    h.onStatus!({ payload: status(true, true) })
    h.statusReplies[0](status(false, false)) // stale snapshot
    const off = await done
    expect(app.status).toEqual(status(true, true))
    // One re-poll ~3 s later replaces it with the backend's current state.
    vi.advanceTimersByTime(2900)
    expect(h.statusReplies.length).toBe(1)
    vi.advanceTimersByTime(200)
    expect(h.statusReplies.length).toBe(2)
    h.statusReplies[1](status(true, false))
    await flush()
    expect(app.status).toEqual(status(true, false))
    vi.advanceTimersByTime(10000)
    expect(h.statusReplies.length).toBe(2)
    off()
  })
})
