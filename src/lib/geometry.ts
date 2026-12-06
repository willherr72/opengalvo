// Pure geometry helpers. Convention matches engrave-core: scale about the
// origin, rotate CCW (+Y up), then translate.
import type { BBox, Item, Pt, Shape, Transform } from './types'

export interface View {
  /** pixels per mm */
  scale: number
  /** screen position of the field origin (0, 0) */
  cx: number
  cy: number
}

export function applyTransform(p: Pt, t: Transform): Pt {
  const r = (t.rot_deg * Math.PI) / 180
  const s = Math.sin(r)
  const c = Math.cos(r)
  const x = p[0] * t.scale
  const y = p[1] * t.scale
  return [x * c - y * s + t.x, x * s + y * c + t.y]
}

export function shapeBBox(shape: Shape, t?: Transform): BBox | null {
  let b: BBox | null = null
  for (const ring of [...shape.closed, ...shape.open]) {
    for (const p0 of ring) {
      const p = t ? applyTransform(p0, t) : p0
      if (!b) b = { x0: p[0], y0: p[1], x1: p[0], y1: p[1] }
      else {
        if (p[0] < b.x0) b.x0 = p[0]
        if (p[1] < b.y0) b.y0 = p[1]
        if (p[0] > b.x1) b.x1 = p[0]
        if (p[1] > b.y1) b.y1 = p[1]
      }
    }
  }
  return b
}

/** Bounding box of the item in field coordinates (after its transform). */
export function itemBBox(item: Pick<Item, 'shape' | 'transform'>): BBox | null {
  return shapeBBox(item.shape, item.transform)
}

export function bboxCentre(b: BBox): Pt {
  return [(b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2]
}

export function fieldToScreen(p: Pt, v: View): Pt {
  return [v.cx + p[0] * v.scale, v.cy - p[1] * v.scale]
}

export function screenToField(p: Pt, v: View): Pt {
  return [(p[0] - v.cx) / v.scale, (v.cy - p[1]) / v.scale]
}

/**
 * Translation (dx, dy) that brings `b` inside the field square [-field/2, field/2].
 * (0, 0) when already inside; a box larger than the field is centred on that axis.
 */
export function clampIntoField(b: BBox, field: number): { dx: number; dy: number } {
  const h = field / 2
  const axis = (lo: number, hi: number): number => {
    if (hi - lo > field) return -(lo + hi) / 2
    if (lo < -h) return -h - lo
    if (hi > h) return h - hi
    return 0
  }
  return { dx: axis(b.x0, b.x1), dy: axis(b.y0, b.y1) }
}

/**
 * New transform with the given scale/rotation such that the field point `pivot`
 * (currently the image of local point q) stays where it is.
 */
export function transformAbout(t: Transform, pivot: Pt, scale: number, rot_deg: number): Transform {
  // local point under pivot: invert the current transform
  const r = (t.rot_deg * Math.PI) / 180
  const dx = pivot[0] - t.x
  const dy = pivot[1] - t.y
  const c = Math.cos(r)
  const s = Math.sin(r)
  const q: Pt = [(dx * c + dy * s) / t.scale, (-dx * s + dy * c) / t.scale]
  const next: Transform = { x: 0, y: 0, scale, rot_deg }
  const m = applyTransform(q, next)
  return { x: pivot[0] - m[0], y: pivot[1] - m[1], scale, rot_deg }
}

/** SVG path data for rings in screen space. */
export function ringsToPath(rings: Pt[][], v: View, close: boolean, t?: Transform): string {
  const parts: string[] = []
  for (const ring of rings) {
    if (ring.length === 0) continue
    let d = ''
    for (let i = 0; i < ring.length; i++) {
      const p = fieldToScreen(t ? applyTransform(ring[i], t) : ring[i], v)
      d += (i === 0 ? 'M' : 'L') + p[0].toFixed(2) + ' ' + p[1].toFixed(2)
    }
    parts.push(close ? d + 'Z' : d)
  }
  return parts.join('')
}
