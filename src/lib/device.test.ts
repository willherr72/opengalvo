import { describe, expect, it } from 'vitest'
import { closeTopModal, confirmedItems, modalOpen, pendingFire, fmtTime, freqRange, pushModal } from './device'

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
  it('fires exactly the confirmed items', () => {
    const items = [{ id: 'a', power: 10 }]
    const p = pendingFire({ passes: [], estimate_s: 1, error: null }, items)
    items[0].power = 99
    items.push({ id: 'b', power: 1 })
    expect(confirmedItems(p)).toEqual([{ id: 'a', power: 10 }])
  })
  it('modalOpen tracks stack', () => {
    const a = pushModal(() => {})
    expect(modalOpen()).toBe(true)
    a()
    expect(modalOpen()).toBe(false)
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
