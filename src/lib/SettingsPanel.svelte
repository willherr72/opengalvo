<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { freqRange, pushModal } from './device'
  import { app, errText, selectedItem } from './state.svelte'
  import { toast } from './toastStore.svelte'
  import type { MarkSettings, Preset } from './types'
  import { DEFAULT_SETTINGS } from './types'

  const item = $derived(selectedItem())
  const s = $derived(item?.settings)
  const range = $derived(freqRange(app.machine.profile))
  const freqFixed = $derived(range[0] === range[1])

  type NumKey = 'power_pct' | 'speed_mm_s' | 'freq_khz' | 'passes' | 'pitch_mm' | 'angle_deg'
  interface Rule { min: number; max: number; int?: boolean; exclusiveMin?: boolean; label: string }
  const rules = $derived<Record<NumKey, Rule>>({
    power_pct: { min: 0, max: 100, label: 'Power 0–100 %' },
    speed_mm_s: { min: 0, max: 100000, exclusiveMin: true, label: 'Speed must be above 0' },
    freq_khz: { min: range[0], max: range[1], label: `Frequency ${range[0]}–${range[1]} kHz` },
    passes: { min: 1, max: 1000, int: true, label: 'Passes 1–1000' },
    pitch_mm: { min: 0, max: 100, exclusiveMin: true, label: 'Pitch must be above 0' },
    angle_deg: { min: -360, max: 360, label: 'Angle -360–360°' },
  })

  let errors = $state<Partial<Record<NumKey, string>>>({})

  function setNum(key: NumKey, raw: string) {
    if (!s) return
    const r = rules[key]
    const v = Number(raw)
    const ok =
      raw.trim() !== '' && Number.isFinite(v) &&
      (r.exclusiveMin ? v > r.min : v >= r.min) && v <= r.max && (!r.int || Number.isInteger(v))
    if (!ok) {
      errors[key] = r.label
      return
    }
    delete errors[key]
    s[key] = v
  }

  // Selecting another item resets validation state.
  $effect(() => {
    void app.selectedId
    errors = {}
    presetSel = ''
  })

  // A profile with a single fixed frequency overrides whatever the item carries.
  $effect(() => {
    if (s && freqFixed && s.freq_khz !== range[0]) s.freq_khz = range[0]
  })

  // ---- presets ----
  let presetSel = $state('')
  let nameAsk = $state<string | null>(null)

  async function persist(next: Preset[]) {
    const prev = app.presets
    app.presets = next
    try {
      await invoke('save_presets', { presets: $state.snapshot(next) })
    } catch (e) {
      app.presets = prev
      toast('error', errText(e))
    }
  }

  function applyPreset() {
    const p = app.presets.find((x) => x.name === presetSel)
    if (!p || !s) return
    const v: MarkSettings = { ...DEFAULT_SETTINGS, ...p.settings }
    // Keep the profile's frequency limits.
    v.freq_khz = Math.min(range[1], Math.max(range[0], v.freq_khz))
    Object.assign(s, v)
    errors = {}
  }

  async function savePreset() {
    const name = nameAsk?.trim()
    if (!name || !s) return
    const snap = { ...$state.snapshot(s) } as MarkSettings
    nameAsk = null
    const others = app.presets.filter((p) => p.name !== name)
    await persist([...others, { name, settings: snap }])
    presetSel = name
  }

  async function deletePreset() {
    if (!presetSel) return
    const name = presetSel
    presetSel = ''
    await persist(app.presets.filter((p) => p.name !== name))
  }

  $effect(() => (nameAsk !== null ? pushModal(() => (nameAsk = null)) : undefined))
</script>

<div class="panel">
  <div class="head">Settings</div>
  {#if !item || !s}
    <p class="empty">Select an item to edit its laser settings.</p>
  {:else}
    <div class="name" title={item.name}>{item.name}</div>

    <div class="presets">
      <select bind:value={presetSel} onchange={applyPreset} aria-label="Presets">
        <option value="">Preset…</option>
        {#each app.presets as p (p.name)}<option value={p.name}>{p.name}</option>{/each}
      </select>
      <button onclick={() => (nameAsk = presetSel)}>Save as preset…</button>
      <button onclick={deletePreset} disabled={!presetSel}>Delete</button>
    </div>

    {#snippet num(key: NumKey, label: string, step: string, readonly = false)}
      <label class="f">
        <span>{label}</span>
        <input type="number" {step} value={s![key]} {readonly} class:bad={!!errors[key]}
          oninput={(e) => setNum(key, e.currentTarget.value)} />
        {#if errors[key]}<em>{errors[key]}</em>{/if}
        {#if readonly}<em class="note">Fixed by the {app.machine.profile} profile</em>{/if}
      </label>
    {/snippet}

    {@render num('power_pct', 'Power (%)', '1')}
    {@render num('speed_mm_s', 'Speed (mm/s)', '10')}
    {@render num('freq_khz', 'Frequency (kHz)', '1', freqFixed)}
    {@render num('passes', 'Passes', '1')}

    <label class="chk"><input type="checkbox" bind:checked={s.fill} /> Fill</label>
    {#if s.fill}
      {@render num('pitch_mm', 'Pitch (mm)', '0.01')}
      {@render num('angle_deg', 'Angle (°)', '5')}
    {/if}
    <label class="chk"><input type="checkbox" bind:checked={s.outline} /> Outline</label>
  {/if}
</div>

{#if nameAsk !== null}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-bg" onkeydown={(e) => e.key === 'Enter' && savePreset()}>
    <div class="modal">
      <h3>Save preset</h3>
      <label>Name <input type="text" bind:value={nameAsk} /></label>
      <p class="hint">An existing preset with the same name is replaced.</p>
      <div class="row">
        <button onclick={() => (nameAsk = null)}>Cancel</button>
        <button class="primary" onclick={savePreset} disabled={!nameAsk.trim()}>Save</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .panel { display: flex; flex-direction: column; gap: 8px; padding: 0 12px 12px; }
  .head { padding: 10px 0 2px; font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); }
  .empty { color: var(--muted); font-size: 12px; margin: 4px 0; }
  .name { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .presets { display: flex; flex-wrap: wrap; gap: 6px; }
  .presets select { flex: 1 1 100%; }
  .f { display: flex; flex-direction: column; gap: 3px; color: var(--muted); font-size: 12px; }
  .f input { width: 100%; }
  .f input[readonly] { opacity: 0.6; }
  .f input.bad { border-color: var(--danger); }
  .f em { color: var(--danger); font-style: normal; font-size: 11px; }
  .f em.note { color: var(--muted); }
  .chk { display: flex; align-items: center; gap: 6px; }
  .chk input { padding: 0; accent-color: var(--accent); }

  .modal-bg { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); display: grid; place-items: center; z-index: 10; }
  .modal { width: 320px; padding: 16px; background: var(--panel); border: 1px solid var(--border-strong); border-radius: 10px; display: flex; flex-direction: column; gap: 10px; }
  .modal h3 { margin: 0; font-size: 14px; }
  .modal label { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 12px; }
  .hint { margin: 0; color: var(--muted); font-size: 12px; }
  .row { display: flex; justify-content: flex-end; gap: 8px; }
  .primary { background: var(--select); border-color: var(--select); color: #06101c; font-weight: 600; }
</style>
