<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { pushModal } from './device'
  import { app, errText } from './state.svelte'
  import { toast } from './toastStore.svelte'
  import CalibrateWizard from './CalibrateWizard.svelte'
  import type { MachineConfig } from './types'

  let { onclose }: { onclose: () => void } = $props()

  let cfg = $state<MachineConfig>({ ...$state.snapshot(app.machine), offset_mm: [...app.machine.offset_mm] as [number, number] })
  let wizard = $state(false)
  let saving = $state(false)

  $effect(() => pushModal(onclose))

  const valid = $derived(cfg.field_mm > 0 && Number.isFinite(cfg.field_mm) && Number.isFinite(cfg.offset_mm[0]) && Number.isFinite(cfg.offset_mm[1]))

  async function save() {
    saving = true
    try {
      const c = $state.snapshot(cfg) as MachineConfig
      await invoke('save_machine', { config: c })
      app.machine = await invoke<MachineConfig>('get_machine')
      toast('info', 'Machine settings saved')
      onclose()
    } catch (e) {
      toast('error', errText(e))
    } finally {
      saving = false
    }
  }

</script>

<div class="modal-bg" role="presentation">
  <div class="modal" role="dialog" tabindex="-1" aria-modal="true" aria-label="Machine settings">
    <h3>Machine settings</h3>
    <label>Laser profile
      <select bind:value={cfg.profile}>
        <option value="tbk-dpss">TBK 958M (5 W DPSS)</option>
        <option value="fiber">Standard fiber (unverified)</option>
      </select>
    </label>
    {#if cfg.profile === 'fiber'}<p class="warn">The fiber profile is unverified on real hardware.</p>{/if}
    <label>Field size (mm) <input type="number" min="1" step="0.001" bind:value={cfg.field_mm} /></label>
    <div class="checks">
      <label class="check"><input type="checkbox" bind:checked={cfg.swap_xy} /> Swap X/Y</label>
      <label class="check"><input type="checkbox" bind:checked={cfg.negate_x} /> Negate X</label>
      <label class="check"><input type="checkbox" bind:checked={cfg.negate_y} /> Negate Y</label>
    </div>
    <div class="two">
      <label>Offset X (mm) <input type="number" step="0.1" bind:value={cfg.offset_mm[0]} /></label>
      <label>Offset Y (mm) <input type="number" step="0.1" bind:value={cfg.offset_mm[1]} /></label>
    </div>
    <label>Red pointer port <input type="number" min="0" step="1" bind:value={cfg.red_port} /></label>
    <p class="hint">{cfg.calibrated ? 'Calibrated.' : 'Not calibrated yet.'}</p>
    <div class="row">
      <button onclick={() => (wizard = true)}>Calibrate…</button>
      <span class="grow"></span>
      <button onclick={onclose}>Cancel</button>
      <button class="primary" onclick={save} disabled={!valid || saving}>Save</button>
    </div>
  </div>
</div>

{#if wizard}
  <CalibrateWizard current={cfg} onsaved={onclose} onclose={() => (wizard = false)} />
{/if}

<style>
  .modal-bg { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); display: grid; place-items: center; z-index: 10; }
  .modal {
    width: 360px; max-width: 94vw; padding: 16px; background: var(--panel); border: 1px solid var(--border-strong);
    border-radius: 10px; display: flex; flex-direction: column; gap: 10px;
  }
  h3 { margin: 0; font-size: 14px; }
  label { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 12px; }
  input[type='number'], select { width: 100%; }
  .checks { display: flex; gap: 14px; }
  .check { flex-direction: row; align-items: center; gap: 5px; }
  .check input { accent-color: var(--accent); }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .hint { margin: 0; color: var(--muted); font-size: 12px; }
  .warn { margin: 0; padding: 6px 8px; border: 1px solid #f0b429; border-radius: 6px; color: #f0b429; font-size: 12px; }
  .row { display: flex; gap: 8px; align-items: center; margin-top: 4px; }
  .grow { flex: 1; }
  .primary { background: var(--select); border-color: var(--select); color: #06101c; font-weight: 600; }
</style>
