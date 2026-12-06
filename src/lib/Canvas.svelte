<script lang="ts">
  import { modalOpen } from './device'
  import {
    bboxCentre,
    clampIntoField,
    fieldToScreen,
    itemBBox,
    ringsToPath,
    screenToField,
    transformAbout,
    type View,
  } from './geometry'
  import { app, fetchPreview, selectedItem, visibleItems, errText } from './state.svelte'
  import type { BBox, Pt, Transform, UiItem } from './types'

  let w = $state(600)
  let h = $state(500)
  let svg: SVGSVGElement | undefined = $state()

  const PAD = 28
  const field = $derived(app.machine.field_mm)
  const view: View = $derived.by(() => {
    const size = Math.max(50, Math.min(w, h) - PAD * 2)
    return { scale: size / field, cx: w / 2, cy: h / 2 }
  })

  const half = $derived(field / 2)
  const fieldRect = $derived.by(() => {
    const a = fieldToScreen([-half, half], view)
    return { x: a[0], y: a[1], size: field * view.scale }
  })
  const gridPath = $derived.by(() => {
    let d = ''
    for (let m = -Math.floor(half / 10) * 10; m <= half; m += 10) {
      if (m === 0) continue
      const a = fieldToScreen([m, -half], view)
      const b = fieldToScreen([m, half], view)
      d += `M${a[0].toFixed(1)} ${a[1].toFixed(1)}L${b[0].toFixed(1)} ${b[1].toFixed(1)}`
      const c = fieldToScreen([-half, m], view)
      const e = fieldToScreen([half, m], view)
      d += `M${c[0].toFixed(1)} ${c[1].toFixed(1)}L${e[0].toFixed(1)} ${e[1].toFixed(1)}`
    }
    return d
  })
  const axesPath = $derived.by(() => {
    const a = fieldToScreen([-half, 0], view)
    const b = fieldToScreen([half, 0], view)
    const c = fieldToScreen([0, -half], view)
    const d = fieldToScreen([0, half], view)
    return `M${a[0]} ${a[1]}L${b[0]} ${b[1]}M${c[0]} ${c[1]}L${d[0]} ${d[1]}`
  })

  // ---- selection geometry (screen space) ----
  const sel = $derived(app.items.find((i) => i.id === app.selectedId))
  const selBox = $derived(sel ? itemBBox(sel) : null)
  const selRect = $derived.by(() => {
    if (!selBox) return null
    const tl = fieldToScreen([selBox.x0, selBox.y1], view)
    const br = fieldToScreen([selBox.x1, selBox.y0], view)
    return { x: tl[0], y: tl[1], w: br[0] - tl[0], h: br[1] - tl[1] }
  })

  // ---- hatch preview (debounced) ----
  let hatchRuns = $state.raw<Pt[][]>([])
  const hatchPath = $derived(app.showHatch ? ringsToPath(hatchRuns, view, false) : '')
  let previewError = $state<string | null>(null)
  let estimate = $state(0)
  let seq = 0

  const previewKey = $derived(
    app.items
      .filter((i) => i.visible)
      .map(
        (i) =>
          `${i.id}|${i.shape.closed.length}|${i.shape.open.length}|${JSON.stringify(i.transform)}|${JSON.stringify(i.settings)}`,
      )
      .join('~') + `#${field}`,
  )

  $effect(() => {
    void previewKey
    const items = visibleItems()
    const mine = ++seq
    const timer = setTimeout(async () => {
      if (items.length === 0) {
        hatchRuns = []
        previewError = null
        estimate = 0
        return
      }
      try {
        const r = await fetchPreview(items)
        if (mine !== seq) return
        previewError = r.error
        estimate = r.estimate_s
        hatchRuns = r.error ? [] : r.runs
      } catch (e) {
        if (mine !== seq) return
        previewError = errText(e)
        hatchRuns = []
      }
    }, 250)
    return () => clearTimeout(timer)
  })

  // ---- interaction ----
  type Drag =
    | { kind: 'move'; id: string; start: Pt; t0: Transform; box: BBox }
    | { kind: 'scale'; id: string; pivot: Pt; d0: number; t0: Transform }
    | { kind: 'rotate'; id: string; pivot: Pt; a0: number; t0: Transform }
  let drag: Drag | null = null

  function fieldPoint(e: PointerEvent): Pt {
    const r = svg!.getBoundingClientRect()
    return screenToField([e.clientX - r.left, e.clientY - r.top], view)
  }

  function target(id: string): UiItem | undefined {
    return app.items.find((i) => i.id === id)
  }

  function begin(e: PointerEvent, d: Drag) {
    drag = d
    svg!.setPointerCapture(e.pointerId)
    e.stopPropagation()
    e.preventDefault()
  }

  function onItemDown(e: PointerEvent, it: UiItem) {
    if (e.button !== 0) return
    app.selectedId = it.id
    const box = itemBBox(it)
    if (!box) return
    begin(e, { kind: 'move', id: it.id, start: fieldPoint(e), t0: { ...it.transform }, box })
  }

  function onScaleDown(e: PointerEvent) {
    if (!sel || !selBox) return
    const pivot = bboxCentre(selBox)
    const p = fieldPoint(e)
    const d0 = Math.hypot(p[0] - pivot[0], p[1] - pivot[1])
    if (d0 < 1e-6) return
    begin(e, { kind: 'scale', id: sel.id, pivot, d0, t0: { ...sel.transform } })
  }

  function onRotateDown(e: PointerEvent) {
    if (!sel || !selBox) return
    const pivot = bboxCentre(selBox)
    const p = fieldPoint(e)
    begin(e, { kind: 'rotate', id: sel.id, pivot, a0: Math.atan2(p[1] - pivot[1], p[0] - pivot[0]), t0: { ...sel.transform } })
  }

  function onMove(e: PointerEvent) {
    if (!drag) return
    const it = target(drag.id)
    if (!it) return
    const p = fieldPoint(e)
    if (drag.kind === 'move') {
      let dx = p[0] - drag.start[0]
      let dy = p[1] - drag.start[1]
      const b = drag.box
      const c = clampIntoField({ x0: b.x0 + dx, y0: b.y0 + dy, x1: b.x1 + dx, y1: b.y1 + dy }, field)
      dx += c.dx
      dy += c.dy
      it.transform.x = drag.t0.x + dx
      it.transform.y = drag.t0.y + dy
    } else {
      let scale = drag.t0.scale
      let rot = drag.t0.rot_deg
      if (drag.kind === 'scale') {
        const d = Math.hypot(p[0] - drag.pivot[0], p[1] - drag.pivot[1])
        scale = Math.max(1e-4, (drag.t0.scale * d) / drag.d0)
      } else {
        const a = Math.atan2(p[1] - drag.pivot[1], p[0] - drag.pivot[0])
        rot = drag.t0.rot_deg + ((a - drag.a0) * 180) / Math.PI
        if (e.shiftKey) rot = Math.round(rot / 15) * 15
      }
      const t = transformAbout(drag.t0, drag.pivot, scale, rot)
      const b = itemBBox({ shape: it.shape, transform: t })
      if (!b) return
      if (b.x1 - b.x0 > field || b.y1 - b.y0 > field) return // would not fit
      const c = clampIntoField(b, field)
      it.transform.x = t.x + c.dx
      it.transform.y = t.y + c.dy
      it.transform.scale = t.scale
      it.transform.rot_deg = t.rot_deg
    }
  }

  function onUp() {
    drag = null
  }

  function nudge(it: UiItem, dx: number, dy: number) {
    const b = itemBBox(it)
    if (!b) return
    const c = clampIntoField({ x0: b.x0 + dx, y0: b.y0 + dy, x1: b.x1 + dx, y1: b.y1 + dy }, field)
    it.transform.x += dx + c.dx
    it.transform.y += dy + c.dy
  }

  function onKey(e: KeyboardEvent) {
    if (modalOpen()) return
    const el = e.target as HTMLElement | null
    if (el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable)) return
    const it = selectedItem()
    if (!it) return
    const step = e.shiftKey ? 1 : 0.1
    const d: Record<string, [number, number]> = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, step],
      ArrowDown: [0, -step],
    }
    const v = d[e.key]
    if (!v) return
    e.preventDefault()
    nudge(it, v[0], v[1])
  }

  export function centreSelection() {
    const it = selectedItem()
    const b = it && itemBBox(it)
    if (!it || !b) return
    const c = bboxCentre(b)
    nudge(it, -c[0], -c[1])
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="wrap" bind:clientWidth={w} bind:clientHeight={h}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <svg
    bind:this={svg}
    width={w}
    height={h}
    onpointermove={onMove}
    onpointerup={onUp}
    onpointercancel={onUp}
    onpointerdown={() => (app.selectedId = null)}
  >
    <rect class="field" x={fieldRect.x} y={fieldRect.y} width={fieldRect.size} height={fieldRect.size} />
    <path class="grid" d={gridPath} />
    <path class="axes" d={axesPath} />
    <rect class="border" x={fieldRect.x} y={fieldRect.y} width={fieldRect.size} height={fieldRect.size} />

    {#if app.showHatch && hatchPath}
      <path class="hatch" d={hatchPath} />
    {/if}

    {#each app.items as it (it.id)}
      {#if it.visible}
        {@const d = ringsToPath(it.shape.closed, view, true, it.transform) + ringsToPath(it.shape.open, view, false, it.transform)}
        <path class="outline" class:selected={it.id === app.selectedId} {d} />
        <path class="hit" {d} onpointerdown={(e) => onItemDown(e, it)} role="presentation" />
      {/if}
    {/each}

    {#if selRect}
      <rect class="selbox" x={selRect.x} y={selRect.y} width={selRect.w} height={selRect.h} />
      <line class="stem" x1={selRect.x + selRect.w / 2} y1={selRect.y} x2={selRect.x + selRect.w / 2} y2={selRect.y - 22} />
      <circle class="handle rot" cx={selRect.x + selRect.w / 2} cy={selRect.y - 22} r="5.5" onpointerdown={onRotateDown} role="presentation" />
      <rect class="handle" x={selRect.x + selRect.w - 5} y={selRect.y - 5} width="10" height="10" onpointerdown={onScaleDown} role="presentation" />
    {/if}

    <text class="tick" x={fieldRect.x} y={fieldRect.y + fieldRect.size + 16}>{-half} mm</text>
    <text class="tick" x={fieldRect.x + fieldRect.size} y={fieldRect.y + fieldRect.size + 16} text-anchor="end">{half} mm</text>
  </svg>

  {#if previewError}
    <div class="overlay err">{previewError}</div>
  {:else if estimate > 0 && app.showHatch}
    <div class="overlay">~{estimate < 90 ? estimate.toFixed(0) + ' s' : (estimate / 60).toFixed(1) + ' min'}</div>
  {/if}
</div>

<style>
  .wrap { position: relative; flex: 1; min-height: 0; min-width: 0; overflow: hidden; }
  svg { display: block; touch-action: none; user-select: none; }
  .field { fill: var(--field); }
  .grid { stroke: var(--grid); stroke-width: 1; fill: none; shape-rendering: crispEdges; }
  .axes { stroke: var(--axis); stroke-width: 1; fill: none; shape-rendering: crispEdges; }
  .border { fill: none; stroke: var(--border-strong); stroke-width: 1.5; shape-rendering: crispEdges; }
  .hatch { stroke: var(--hatch); stroke-width: 0.6; fill: none; opacity: 0.55; pointer-events: none; }
  .outline { fill: none; stroke: var(--outline); stroke-width: 1.2; pointer-events: none; stroke-linejoin: round; }
  .outline.selected { stroke: var(--select); stroke-width: 1.8; }
  .hit { fill: transparent; stroke: transparent; stroke-width: 8; cursor: move; }
  .selbox { fill: none; stroke: var(--select); stroke-width: 1; stroke-dasharray: 4 3; pointer-events: none; }
  .stem { stroke: var(--select); stroke-width: 1; pointer-events: none; }
  .handle { fill: var(--bg); stroke: var(--select); stroke-width: 1.5; }
  .handle:hover { fill: var(--select); }
  rect.handle { cursor: nwse-resize; }
  circle.handle { cursor: grab; }
  .tick { fill: var(--muted); font-size: 11px; pointer-events: none; }
  .overlay {
    position: absolute; right: 12px; bottom: 10px; padding: 3px 9px; border-radius: 6px;
    background: color-mix(in srgb, var(--panel) 85%, transparent); border: 1px solid var(--border);
    font-size: 12px; color: var(--muted); max-width: 60%;
  }
  .overlay.err { color: var(--accent); border-color: color-mix(in srgb, var(--accent) 45%, transparent); }
</style>
