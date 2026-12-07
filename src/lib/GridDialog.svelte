<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { parseList } from './calibrate'
  import * as dev from './device'
  import FireDialog from './FireDialog.svelte'
  import { app, errText } from './state.svelte'
  import { toast } from './toastStore.svelte'
  import type { GridCell, GridSpec, Item } from './types'

  let { onclose }: { onclose: () => void } = $props()

  let powersTxt = $state('20, 40, 60, 80')
  let speedsTxt = $state('300, 600, 1000, 2000')
  let cell = $state(3)
  let pitch = $state(0.05)
  let cx = $state(0)
  let cy = $state(0)
  let preview = $state<{ items: Item[]; cells: GridCell[]; powers: number[]; speeds: number[] } | null>(null)
  let error = $state<string | null>(null)
  let framing = $state(false)
  let pending = $state<dev.PendingFire<Item> | null>(null)
  let working = $state(false)

  const st = $derived(app.status)
  const connected = $derived(st?.connected ?? false)
  const kind = $derived(st?.activity.kind ?? 'Idle')
  const profile = $derived(st?.profile ?? app.machine.profile)
  const canFire = $derived(connected && (st?.watchdog ?? false) && kind === 'Idle')

  // The dialog stays open under the confirm dialog; Esc closes both.
  $effect(() => dev.pushModal(close))

  // An unplug (or a job started elsewhere) ends the frame without this
  // dialog's buttons: drop the flag so the button doesn't claim it's framing.
  $effect(() => {
    if (framing && dev.frameEnded(kind, connected)) framing = false
  })

  function close() {
    if (framing) void dev.stopFrame().catch(() => {})
    framing = false
    onclose()
  }

  function spec(): GridSpec | null {
    const powers = parseList(powersTxt)
    const speeds = parseList(speedsTxt)
    if (!powers) return void (error = 'Powers must be a comma-separated list of numbers'), null
    if (!speeds) return void (error = 'Speeds must be a comma-separated list of numbers'), null
    const f = dev.freqRange(profile)[0]
    return { powers, speeds, cell_mm: cell, pitch_mm: pitch, freq_khz: f, centre: [cx, cy] }
  }

  async function build(): Promise<{ items: Item[]; cells: GridCell[]; spec: GridSpec } | null> {
    error = null
    const s = spec()
    if (!s) return null
    try {
      const g = await invoke<{ items: Item[]; cells: GridCell[] }>('grid_items', { spec: s })
      return { ...g, spec: s }
    } catch (e) {
      error = errText(e)
      return null
    }
  }

  async function doPreview() {
    const g = await build()
    preview = g ? { items: g.items, cells: g.cells, powers: g.spec.powers, speeds: g.spec.speeds } : null
  }

  async function toggleFrame() {
    if (framing) {
      framing = false
      await dev.stopFrame().catch((e) => toast('error', errText(e)))
      return
    }
    const g = await build()
    if (!g) return
    try {
      const loops = await dev.frameLoops(g.items, false)
      await dev.frame(loops)
      framing = true
    } catch (e) {
      toast('error', errText(e))
    }
  }

  async function askFire() {
    const g = await build()
    if (!g) return
    if (framing) {
      framing = false
      await dev.stopFrame().catch(() => {})
    }
    working = true
    try {
      const s = await dev.jobSummary(g.items)
      if (s.error) return void toast('error', s.error)
      preview = { items: g.items, cells: g.cells, powers: g.spec.powers, speeds: g.spec.speeds }
      pending = dev.pendingFire(s, g.items)
    } catch (e) {
      toast('error', errText(e))
    } finally {
      working = false
    }
  }

  async function confirmFire() {
    const p = pending
    pending = null
    if (!p || !canFire) return
    try {
      await dev.fire(dev.confirmedItems(p))
    } catch (e) {
      toast('error', errText(e))
    }
  }

  // Legend: rows = powers, columns = speeds; cells come back in the backend's order, so look them up.
  function cellAt(p: number, v: number): GridCell | undefined {
    return preview?.cells.find((c) => c.power_pct === p && c.speed_mm_s === v)
  }
</script>

<div class="modal-bg" role="presentation">
  <div class="modal" role="dialog" tabindex="-1" aria-modal="true" aria-label="Test grid">
    <h3>Power / speed test grid</h3>
    <label>Powers (%, comma list) <input type="text" bind:value={powersTxt} /></label>
    <label>Speeds (mm/s, comma list) <input type="text" bind:value={speedsTxt} /></label>
    <div class="grid4">
      <label>Cell (mm) <input type="number" min="0.5" step="0.5" bind:value={cell} /></label>
      <label>Pitch (mm) <input type="number" min="0.005" step="0.005" bind:value={pitch} /></label>
      <label>Centre X <input type="number" step="1" bind:value={cx} /></label>
      <label>Centre Y <input type="number" step="1" bind:value={cy} /></label>
    </div>
    {#if error}<p class="err">{error}</p>{/if}

    {#if preview}
      <div class="legend">
        <table>
          <thead>
            <tr><th>%  \ mm/s</th>{#each preview.speeds as v (v)}<th>{v}</th>{/each}</tr>
          </thead>
          <tbody>
            {#each preview.powers as p (p)}
              <tr>
                <th>{p}</th>
                {#each preview.speeds as v (v)}
                  {@const c = cellAt(p, v)}
                  <td title={c ? `centre ${c.centre[0].toFixed(1)}, ${c.centre[1].toFixed(1)} mm` : ''}>{c ? '■' : '–'}</td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <p class="hint">{preview.cells.length} cells, plus an orientation mark. Not added to the canvas.</p>
    {/if}

    <div class="row">
      <button onclick={doPreview}>Preview</button>
      <button class:on={framing} onclick={toggleFrame} disabled={!connected || (kind !== 'Idle' && !framing)}>
        {framing ? 'Stop frame' : 'Frame grid'}
      </button>
      <button class="fire" onclick={askFire} disabled={!canFire || working}
        title={canFire ? 'Fire the grid (asks for confirmation)' : 'Needs a connection, a running watchdog and an idle laser'}>
        Fire grid
      </button>
      <span class="grow"></span>
      <button onclick={close}>Close</button>
    </div>
  </div>
</div>

{#if pending}
  <FireDialog summary={pending.summary} {profile} {canFire} onfire={confirmFire} oncancel={() => (pending = null)} />
{/if}

<style>
  .modal-bg { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); display: grid; place-items: center; z-index: 10; }
  .modal {
    width: 440px; max-width: 94vw; max-height: 94vh; overflow-y: auto; padding: 16px; background: var(--panel);
    border: 1px solid var(--border-strong); border-radius: 10px; display: flex; flex-direction: column; gap: 10px;
  }
  h3 { margin: 0; font-size: 14px; }
  label { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 12px; }
  input { width: 100%; }
  .grid4 { display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px; }
  .hint { margin: 0; color: var(--muted); font-size: 12px; }
  .err { margin: 0; color: var(--danger); font-size: 12px; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .grow { flex: 1; }
  button.on { background: var(--select-bg); border-color: var(--select); }
  .fire { background: var(--accent); border-color: var(--accent); color: #fff; font-weight: 700; }
  .legend { overflow-x: auto; }
  table { border-collapse: collapse; font-variant-numeric: tabular-nums; }
  th { color: var(--muted); font-weight: 500; font-size: 11px; padding: 3px 8px; text-align: center; }
  td { padding: 3px 8px; border: 1px solid var(--border); text-align: center; color: var(--accent); }
</style>
