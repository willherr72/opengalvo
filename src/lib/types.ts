// TypeScript mirrors of the Rust wire types (serde JSON). Pt is a 2-element array.

export type Pt = [number, number]

export interface Shape {
  closed: Pt[][]
  open: Pt[][]
}

export interface Transform {
  x: number
  y: number
  scale: number
  rot_deg: number
}

export interface MarkSettings {
  power_pct: number
  speed_mm_s: number
  freq_khz: number
  passes: number
  fill: boolean
  pitch_mm: number
  angle_deg: number
  outline: boolean
}

/** Wire shape of engrave_core::Item. */
export interface Item {
  id: string
  name: string
  shape: Shape
  transform: Transform
  settings: MarkSettings
}

/** Item as held by the editor: `visible: false` items are not compiled, previewed or framed. */
export interface UiItem extends Item {
  visible: boolean
}

export interface BBox {
  x0: number
  y0: number
  x1: number
  y1: number
}

export type Activity =
  | { kind: 'Idle' }
  | { kind: 'Framing' }
  | { kind: 'DryRun' }
  | { kind: 'Firing'; pass: number; passes: number }
  | { kind: 'Grid' }

export interface DeviceStatus {
  connected: boolean
  activity: Activity
  watchdog: boolean
  message: string | null
  profile: string
}

export interface Preset {
  name: string
  settings: MarkSettings
}

export interface MachineConfig {
  field_mm: number
  swap_xy: boolean
  negate_x: boolean
  negate_y: boolean
  offset_mm: [number, number]
  red_port: number
  profile: string
  calibrated: boolean
}

export interface GridSpec {
  powers: number[]
  speeds: number[]
  cell_mm: number
  pitch_mm: number
  freq_khz: number
  centre: Pt
}

export interface GridCell {
  power_pct: number
  speed_mm_s: number
  centre: Pt
}

export interface PreviewResult {
  runs: Pt[][]
  estimate_s: number
  error: string | null
}

export interface Project {
  version: number
  items: Item[]
}

export const DEFAULT_SETTINGS: MarkSettings = {
  power_pct: 40,
  speed_mm_s: 500,
  freq_khz: 30,
  passes: 1,
  fill: true,
  pitch_mm: 0.05,
  angle_deg: 0,
  outline: false,
}

export const DEFAULT_MACHINE: MachineConfig = {
  field_mm: 208,
  swap_xy: true,
  negate_x: false,
  negate_y: false,
  offset_mm: [0, 0],
  red_port: 0,
  profile: 'tbk-dpss',
  calibrated: false,
}
