<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { calibrate, armsPerpendicular, type Dir } from './calibrate'
  import * as dev from './device'
  import { app, errText } from './state.svelte'
  import { toast } from './toastStore.svelte'
  import type { MachineConfig } from './types'

  let { current, onsaved, onclose }: { current: MachineConfig; onsaved: () => void; onclose: () => void } = $props()

  const DIRS: Dir[] = ['right', 'left', 'back', 'front']
  const TRACE_S = 20

  let step = $state(1)
  let tracing = $state(false)
  let measured = $state<number>(NaN)
  let xArm = $state<Dir>('right')
  let yArm = $state<Dir>('back')
  let saving = $state(false)
  let tracingTimer: ReturnType<typeof setTimeout> | undefined

  $effect(() => dev.pushModal(onclose))

  // The trace ends by itself (done event), on Stop, or on error.
  $effect(() => {
    let off: (() => void) | undefined
    let dead = false
    dev
      .listenDevice({
        progress: () => {},
        done: () => endTrace(),
        error: () => endTrace(),
      })
      .then((f) => (dead ? f() : (off = f)))
    return () => {
      dead = true
      off?.()
      clearTimeout(tracingTimer)
    }
  })

  function endTrace() {
    tracing = false
    clearTimeout(tracingTimer)
  }

  async function trace() {
    tracing = true
    clearTimeout(tracingTimer)
    tracingTimer = setTimeout(endTrace, (TRACE_S + 3) * 1000)
    try {
      await invoke('orient_trace')
    } catch (e) {
      endTrace()
      toast('error', errText(e))
    }
  }

  async function stopTrace() {
    try {
      await dev.stop()
    } catch (e) {
      toast('error', errText(e))
    }
    endTrace()
  }

  const okMeasured = $derived(Number.isFinite(measured) && measured > 0)
  const okArms = $derived(armsPerpendicular(xArm, yArm))
  const result = $derived(okMeasured && okArms ? calibrate(measured, xArm, yArm) : null)

  async function save() {
    if (!result) return
    saving = true
    try {
      const c: MachineConfig = { ...$state.snapshot(current), ...result, calibrated: true }
      await invoke('save_machine', { config: c })
      app.machine = await invoke<MachineConfig>('get_machine')
      toast('info', 'Calibration saved')
      onsaved()
    } catch (e) {
      toast('error', errText(e))
    } finally {
      saving = false
    }
  }

  const yn = (b: boolean) => (b ? 'yes' : 'no')
</script>

<div class="modal-bg" role="presentation">
  <div class="modal" role="dialog" tabindex="-1" aria-modal="true" aria-label="Calibrate">
    <h3>Calibrate field ({step}/3)</h3>

    {#if step === 1}
      <p class="hint">
        Put a card or paper on the bed and press Trace. The red pointer draws a square for about {TRACE_S} s,
        with a long arm and a short arm inside it. Measure one side of the square in mm, and note which way the long
        and short arms point.
      </p>
      <div class="row">
        <button onclick={trace} disabled={tracing || !app.status?.connected}>{tracing ? `Tracing (~${TRACE_S} s)…` : 'Trace'}</button>
        <button class="stop" onclick={stopTrace} disabled={!tracing}>Stop</button>
        {#if !app.status?.connected}<span class="hint">Connect to the laser first</span>{/if}
      </div>
    {:else if step === 2}
      <label>Measured side of the square (mm)
        <input type="number" min="0" step="0.1" bind:value={measured} />
      </label>
      <label>Long arm points (seen from the front of the machine)
        <select bind:value={xArm}>{#each DIRS as d (d)}<option value={d}>{d}</option>{/each}</select>
      </label>
      <label>Short arm points
        <select bind:value={yArm}>{#each DIRS as d (d)}<option value={d}>{d}</option>{/each}</select>
      </label>
      {#if !okArms}<p class="err">The two arms must be at right angles (one left/right, the other back/front).</p>{/if}
    {:else if result}
      <table>
        <thead><tr><th></th><th>Current</th><th>New</th></tr></thead>
        <tbody>
          <tr><td>Field size</td><td>{current.field_mm} mm</td><td>{result.field_mm} mm</td></tr>
          <tr><td>Swap X/Y</td><td>{yn(current.swap_xy)}</td><td>{yn(result.swap_xy)}</td></tr>
          <tr><td>Negate X</td><td>{yn(current.negate_x)}</td><td>{yn(result.negate_x)}</td></tr>
          <tr><td>Negate Y</td><td>{yn(current.negate_y)}</td><td>{yn(result.negate_y)}</td></tr>
        </tbody>
      </table>
      <p class="hint">Saving applies these and marks the machine as calibrated. Other settings are kept.</p>
    {/if}

    <div class="row">
      <button onclick={onclose}>Cancel</button>
      <span class="grow"></span>
      {#if step > 1}<button onclick={() => step--} disabled={saving}>Back</button>{/if}
      {#if step === 1}
        <button class="primary" onclick={() => (step = 2)} disabled={tracing}>Next</button>
      {:else if step === 2}
        <button class="primary" onclick={() => (step = 3)} disabled={!result}>Next</button>
      {:else}
        <button class="primary" onclick={save} disabled={!result || saving}>Save</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .modal-bg { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); display: grid; place-items: center; z-index: 12; }
  .modal {
    width: 380px; max-width: 94vw; padding: 16px; background: var(--panel); border: 1px solid var(--border-strong);
    border-radius: 10px; display: flex; flex-direction: column; gap: 10px;
  }
  h3 { margin: 0; font-size: 14px; }
  label { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 12px; }
  input, select { width: 100%; }
  .hint { margin: 0; color: var(--muted); font-size: 12px; }
  .err { margin: 0; color: var(--danger); font-size: 12px; }
  .row { display: flex; gap: 8px; align-items: center; }
  .grow { flex: 1; }
  .stop { border-color: var(--danger); color: var(--danger); font-weight: 700; }
  .primary { background: var(--select); border-color: var(--select); color: #06101c; font-weight: 600; }
  table { border-collapse: collapse; width: 100%; font-variant-numeric: tabular-nums; }
  th { text-align: left; color: var(--muted); font-weight: 500; font-size: 11px; padding: 2px 6px; }
  td { padding: 3px 6px; border-top: 1px solid var(--border); }
</style>
