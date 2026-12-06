// Port of prototype/tbk/tbk.py::cmd_calibrate.
export type Dir = 'right' | 'left' | 'back' | 'front'

/** Orient square is centre +/- this many counts, so one side is 2 * ORIENT_HALF counts. */
export const ORIENT_HALF = 0x2000

export interface CalibrationResult {
  field_mm: number
  swap_xy: boolean
  negate_x: boolean
  negate_y: boolean
}

/**
 * `xArm`/`yArm`: where the long (board +X) and short (board +Y) arm point, seen from the
 * front of the machine. We want our +X = right and +Y = back.
 */
export function calibrate(measuredMm: number, xArm: Dir, yArm: Dir): CalibrationResult {
  const counts = 2 * ORIENT_HALF
  const field_mm = Math.round(((measuredMm * 65536) / counts) * 1000) / 1000
  if (xArm === 'right' || xArm === 'left') {
    return { field_mm, swap_xy: false, negate_x: xArm === 'left', negate_y: yArm === 'front' }
  }
  return { field_mm, swap_xy: true, negate_x: yArm === 'left', negate_y: xArm === 'front' }
}

/** True when the two arms are on perpendicular axes (a physically possible combination). */
export function armsPerpendicular(xArm: Dir, yArm: Dir): boolean {
  const horiz = (d: Dir) => d === 'left' || d === 'right'
  return horiz(xArm) !== horiz(yArm)
}

/** "20, 40,60" -> [20,40,60]; null when empty or any entry is not a finite number. */
export function parseList(s: string): number[] | null {
  const parts = s.split(',').map((p) => p.trim()).filter((p) => p !== '')
  if (!parts.length) return null
  const out = parts.map(Number)
  return out.every((v) => Number.isFinite(v)) ? out : null
}
