import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { bboxCentre, clampIntoField, itemBBox, transformAbout } from './geometry'
import type { DeviceStatus, Item, MachineConfig, Preset, PreviewResult, UiItem } from './types'
import { DEFAULT_MACHINE } from './types'

export const app = $state({
  items: [] as UiItem[],
  selectedId: null as string | null,
  machine: { ...DEFAULT_MACHINE } as MachineConfig,
  status: null as DeviceStatus | null,
  presets: [] as Preset[],
  showHatch: true,
  /** Last error/notice for the toolbar. */
  notice: null as string | null,
})

export function selectedItem(): UiItem | undefined {
  return app.items.find((i) => i.id === app.selectedId)
}

/** Plain wire items (visible only) for compile/preview/frame/fire. */
export function visibleItems(): Item[] {
  return app.items.filter((i) => i.visible).map(stripUi)
}

export function stripUi(i: UiItem): Item {
  const { visible: _v, ...rest } = $state.snapshot(i) as UiItem
  return rest
}

export function allItems(): Item[] {
  return app.items.map(stripUi)
}

export function newId(): string {
  return crypto.randomUUID()
}

/** Place a freshly imported item: fit into the field, centre it, select it. */
export function addItem(item: Item): void {
  const ui: UiItem = { ...item, id: item.id || newId(), visible: true }
  if (app.items.some((i) => i.id === ui.id)) ui.id = newId()
  let b = itemBBox(ui)
  if (b) {
    const w = b.x1 - b.x0
    const h = b.y1 - b.y0
    const lim = app.machine.field_mm * 0.9
    const k = Math.max(w, h) > lim ? lim / Math.max(w, h) : 1
    const c = bboxCentre(b)
    ui.transform = transformAbout(ui.transform, c, ui.transform.scale * k, ui.transform.rot_deg)
    b = itemBBox(ui)!
    const m = bboxCentre(b)
    ui.transform = { ...ui.transform, x: ui.transform.x - m[0], y: ui.transform.y - m[1] }
  }
  app.items.push(ui)
  app.selectedId = ui.id
}

export function removeItem(id: string): void {
  const k = app.items.findIndex((i) => i.id === id)
  if (k < 0) return
  app.items.splice(k, 1)
  if (app.selectedId === id) app.selectedId = null
}

export function duplicateItem(id: string): void {
  const src = app.items.find((i) => i.id === id)
  if (!src) return
  const copy = $state.snapshot(src) as UiItem
  copy.id = newId()
  copy.name = src.name + ' copy'
  copy.transform.x += 2
  copy.transform.y -= 2
  const b = itemBBox(copy)
  if (b) {
    const d = clampIntoField(b, app.machine.field_mm)
    copy.transform.x += d.dx
    copy.transform.y += d.dy
  }
  app.items.splice(app.items.findIndex((i) => i.id === id) + 1, 0, copy)
  app.selectedId = copy.id
}

export function setItems(items: Item[]): void {
  app.items = items.map((i) => ({ ...i, visible: true }))
  app.selectedId = null
}

export function notify(msg: string | null): void {
  app.notice = msg
}

export function errText(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : String(e)
}

export async function fetchPreview(items: Item[]): Promise<PreviewResult> {
  return invoke<PreviewResult>('preview', { items })
}

/** Load config/presets/status and subscribe to device events. Returns an unsubscribe fn. */
export async function initState(): Promise<() => void> {
  const offs: Array<() => void> = []
  try {
    offs.push(await listen<DeviceStatus>('device://status', (e) => (app.status = e.payload)))
  } catch {
    /* not running inside Tauri */
  }
  try {
    app.machine = await invoke<MachineConfig>('get_machine')
    app.presets = await invoke<Preset[]>('get_presets')
    const s = await invoke<DeviceStatus>('device_status')
    // A device://status event that arrived meanwhile is newer: keep it.
    if (app.status === null) app.status = s
  } catch (e) {
    notify(errText(e))
  }
  // Re-poll once: catches a status emitted before the listener was attached.
  const repoll = setTimeout(() => {
    invoke<DeviceStatus>('device_status')
      .then((s) => (app.status = s))
      .catch(() => {})
  }, 3000)
  offs.push(() => clearTimeout(repoll))
  return () => offs.forEach((f) => f())
}
