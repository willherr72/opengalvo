import { describe, expect, it } from 'vitest'
import { closeTopModal, fmtTime, freqRange, pushModal } from './device'

describe('device helpers', () => {
  it('formats m:ss', () => {
    expect(fmtTime(0)).toBe('0:00')
    expect(fmtTime(75.4)).toBe('1:15')
    expect(fmtTime(600)).toBe('10:00')
  })
  it('profile ranges', () => {
    expect(freqRange('tbk-dpss')).toEqual([30, 30])
    expect(freqRange('fiber')).toEqual([20, 80])
  })
  it('modal stack closes top first', () => {
    const log: string[] = []
    const a = pushModal(() => log.push('a'))
    const b = pushModal(() => log.push('b'))
    expect(closeTopModal()).toBe(true)
    b()
    expect(closeTopModal()).toBe(true)
    a()
    expect(closeTopModal()).toBe(false)
    expect(log).toEqual(['b', 'a'])
  })
})
