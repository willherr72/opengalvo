import { describe, expect, it } from 'vitest'
import {
  applyTransform,
  clampIntoField,
  fieldToScreen,
  itemBBox,
  screenToField,
  transformAbout,
} from './geometry'
import type { Item } from './types'
import { DEFAULT_SETTINGS } from './types'

const near = (a: number, b: number) => expect(Math.abs(a - b)).toBeLessThan(1e-9)

describe('applyTransform', () => {
  it('matches engrave-core transform_rotates_ccw_then_translates', () => {
    const p = applyTransform([1, 0], { x: 1, y: 0, scale: 2, rot_deg: 90 })
    near(p[0], 1)
    near(p[1], 2)
  })
})

describe('view mapping', () => {
  const v = { scale: 3.5, cx: 400, cy: 300 }
  it('puts +Y up and inverts exactly', () => {
    expect(fieldToScreen([0, 0], v)).toEqual([400, 300])
    expect(fieldToScreen([0, 10], v)[1]).toBeLessThan(300)
    const back = screenToField(fieldToScreen([12.5, -33.25], v), v)
    near(back[0], 12.5)
    near(back[1], -33.25)
  })
})

describe('clampIntoField', () => {
  it('keeps a bbox inside +-field/2', () => {
    const f = 208
    const b = { x0: 90, y0: -120, x1: 110, y1: -100 }
    const { dx, dy } = clampIntoField(b, f)
    expect(b.x1 + dx).toBeCloseTo(104)
    expect(b.y0 + dy).toBeCloseTo(-104)
    expect(clampIntoField({ x0: -5, y0: -5, x1: 5, y1: 5 }, f)).toEqual({ dx: 0, dy: 0 })
  })
  it('centres an oversize bbox', () => {
    const { dx } = clampIntoField({ x0: -150, y0: 0, x1: 100, y1: 1 }, 208)
    near(dx, 25)
  })
})

describe('itemBBox / transformAbout', () => {
  const item: Item = {
    id: 'a',
    name: 'a',
    shape: { closed: [[[0, 0], [10, 0], [10, 4], [0, 4], [0, 0]]], open: [] },
    transform: { x: 5, y: 5, scale: 1, rot_deg: 0 },
    settings: DEFAULT_SETTINGS,
  }
  it('computes the transformed bbox', () => {
    expect(itemBBox(item)).toEqual({ x0: 5, y0: 5, x1: 15, y1: 9 })
  })
  it('keeps the pivot fixed when scaling and rotating', () => {
    const pivot: [number, number] = [10, 7]
    const t = transformAbout(item.transform, pivot, 2, 90)
    // the local point under the pivot is (5, 2)
    const p = applyTransform([5, 2], t)
    near(p[0], 10)
    near(p[1], 7)
  })
})
