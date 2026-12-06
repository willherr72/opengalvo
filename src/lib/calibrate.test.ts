import { describe, expect, it } from 'vitest'
import { calibrate, parseList } from './calibrate'

describe('calibrate', () => {
  it("matches the owner's real result", () => {
    expect(calibrate(52, 'back', 'right')).toEqual({ field_mm: 208, swap_xy: true, negate_x: false, negate_y: false })
  })
  it('right/back needs no swap or negation', () => {
    expect(calibrate(52, 'right', 'back')).toEqual({ field_mm: 208, swap_xy: false, negate_x: false, negate_y: false })
  })
  it('left/front negates both', () => {
    expect(calibrate(52, 'left', 'front')).toEqual({ field_mm: 208, swap_xy: false, negate_x: true, negate_y: true })
  })
  it('swapped arms: front/left', () => {
    expect(calibrate(27.5, 'front', 'left')).toEqual({ field_mm: 110, swap_xy: true, negate_x: true, negate_y: true })
  })
})

describe('parseList', () => {
  it('parses comma lists and rejects junk', () => {
    expect(parseList('20, 40,60')).toEqual([20, 40, 60])
    expect(parseList('')).toBeNull()
    expect(parseList('1,x')).toBeNull()
  })
})
