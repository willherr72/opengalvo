import { describe, expect, it } from 'vitest'
import { closeTopModal, confirmedItems, frameEnded, modalOpen, onEscape, pendingFire, fmtTime, freqRange, pushModal } from './device'

describe('device helpers', () => {
  it('a local frame flag drops when the laser is lost or a job takes the galvo', () => {
    expect(frameEnded('Framing', true)).toBe(false)
    expect(frameEnded('Idle', true)).toBe(false)
    expect(frameEnded('Idle', false)).toBe(true)
    expect(frameEnded('Framing', false)).toBe(true)
    expect(frameEnded('DryRun', true)).toBe(true)
    expect(frameEnded('Firing', true)).toBe(true)
  })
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
  it('Esc always stops, even when idle and with no modal open', () => {
    let stops = 0
    let prevented = false
    const key = (k: string, defaultPrevented = false) => ({ key: k, defaultPrevented, preventDefault: () => (prevented = true) })
    onEscape(key('Escape'), () => stops++)
    expect(stops).toBe(1)
    expect(prevented).toBe(false)
    onEscape(key('a'), () => stops++)
    onEscape(key('Escape', true), () => stops++)
    expect(stops).toBe(1)
  })
  it('Esc stops and closes open modals in the same press', () => {
    const log: string[] = []
    let prevented = false
    const close = pushModal(() => log.push('closed'))
    onEscape({ key: 'Escape', defaultPrevented: false, preventDefault: () => (prevented = true) }, () => log.push('stop'))
    close()
    expect(log).toEqual(['stop', 'closed'])
    expect(prevented).toBe(true)
  })
})
