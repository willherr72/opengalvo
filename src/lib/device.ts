import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Item, Pt } from './types'

export interface PassSummary {
  power_pct: number
  speed_mm_s: number
  freq_khz: number
  repeat: number
  runs: number
}
export interface JobSummary {
  passes: PassSummary[]
  estimate_s: number
  error: string | null
}
export interface Progress {
  sent_s: number
  total_s: number
  pass: number
  passes: number
}
export interface DoneInfo {
  stopped: boolean
  warnings: string[]
}

/** Frequency range (kHz) per dbk2jp laser profile id. Mirrors crates/dbk2jp profiles. */
export const FREQ_RANGES: Record<string, [number, number]> = {
  'tbk-dpss': [30, 30],
  fiber: [20, 80],
}

export function freqRange(profile: string): [number, number] {
  return FREQ_RANGES[profile] ?? [1, 1000]
}

/** True when a window's own "framing" flag must drop: the laser was lost
 *  (unplugged or powered off) or a dry run or fire has taken the galvo. */
export function frameEnded(kind: string, connected: boolean): boolean {
  return !connected || kind === 'DryRun' || kind === 'Firing'
}

export const connect = () => invoke<void>('connect')
export const disconnect = () => invoke<void>('disconnect')
export const frameLoops = (items: Item[], outline: boolean) =>
  invoke<Pt[][]>('frame_loops', { items, outline })
export const frame = (loops: Pt[][]) => invoke<void>('frame', { loops })
export const stopFrame = () => invoke<void>('stop_frame')
export const dryRun = (items: Item[]) => invoke<void>('dry_run', { items })
export const fire = (items: Item[]) => invoke<void>('fire', { items })
export const stop = () => invoke<void>('stop')
export const jobSummary = (items: Item[]) => invoke<JobSummary>('job_summary', { items })

export async function listenDevice(h: {
  progress: (p: Progress) => void
  done: (d: DoneInfo) => void
  error: (m: string) => void
}): Promise<() => void> {
  const offs: Array<() => void> = []
  try {
    offs.push(await listen<Progress>('device://progress', (e) => h.progress(e.payload)))
    offs.push(await listen<DoneInfo>('device://done', (e) => h.done(e.payload)))
    offs.push(await listen<string>('device://error', (e) => h.error(e.payload)))
  } catch {
    /* not running inside Tauri */
  }
  return () => offs.forEach((f) => f())
}

/** m:ss */
export function fmtTime(s: number): string {
  const t = Math.max(0, Math.round(s))
  return `${Math.floor(t / 60)}:${String(t % 60).padStart(2, '0')}`
}

/** Stack of open modal close functions so Esc closes the top modal instead of stopping. */
const modalClosers: Array<() => void> = []
export function pushModal(close: () => void): () => void {
  modalClosers.push(close)
  return () => {
    const k = modalClosers.indexOf(close)
    if (k >= 0) modalClosers.splice(k, 1)
  }
}
export function modalOpen(): boolean {
  return modalClosers.length > 0
}

/** Everything a fire confirmation showed: the exact items to fire if confirmed. */
export interface PendingFire<T> {
  summary: JobSummary
  items: T[]
}
export function pendingFire<T>(summary: JobSummary, items: T[]): PendingFire<T> {
  return { summary, items: structuredClone(items) }
}
/** The items to hand to `fire`: exactly those that were summarised. */
export function confirmedItems<T>(p: PendingFire<T>): T[] {
  return p.items
}

/** Close all open modals (topmost first); returns false when none was open. */
export function closeAllModals(): boolean {
  if (!modalClosers.length) return false
  for (const c of [...modalClosers].reverse()) c()
  return true
}

/**
 * Esc: always stop (harmless when idle, and it cancels a job that is still
 * compiling after Fire was confirmed), then close every open modal. Does
 * nothing when another handler already consumed the key.
 */
export function onEscape(e: Pick<KeyboardEvent, 'key' | 'defaultPrevented' | 'preventDefault'>, stop: () => void): void {
  if (e.key !== 'Escape' || e.defaultPrevented) return
  stop()
  if (closeAllModals()) e.preventDefault()
}

/** Close the topmost modal; returns false when none was open. */
export function closeTopModal(): boolean {
  const c = modalClosers[modalClosers.length - 1]
  if (!c) return false
  c()
  return true
}
