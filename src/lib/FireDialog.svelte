<script lang="ts">
  import { fmtTime, pushModal, type JobSummary } from './device'

  let { summary, profile, canFire, onfire, oncancel }: {
    summary: JobSummary
    canFire: boolean
    profile: string
    onfire: () => void
    oncancel: () => void
  } = $props()

  const fanWarn = $derived(profile === 'tbk-dpss' && summary.estimate_s > 60)

  let dlg: HTMLDivElement | undefined = $state()
  let cancelBtn: HTMLButtonElement | undefined = $state()
  const ok = $derived(canFire && summary.passes.length > 0)

  $effect(() => pushModal(oncancel))
  $effect(() => cancelBtn?.focus())

  function trap(e: KeyboardEvent) {
    if (e.key !== 'Tab' || !dlg) return
    const f = [...dlg.querySelectorAll<HTMLElement>('button:not(:disabled)')]
    if (!f.length) return
    const first = f[0]
    const last = f[f.length - 1]
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault()
      last.focus()
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault()
      first.focus()
    } else if (!dlg.contains(document.activeElement)) {
      e.preventDefault()
      first.focus()
    }
  }
</script>

<div class="modal-bg" role="presentation">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div class="modal" role="dialog" tabindex="-1" aria-modal="true" aria-label="Confirm fire" bind:this={dlg} onkeydown={trap}>
    <h3>Fire the laser?</h3>
    <table>
      <thead><tr><th>Pass</th><th>Power</th><th>Speed</th><th>Freq</th><th>Repeat</th><th>Runs</th></tr></thead>
      <tbody>
        {#each summary.passes as p, i (i)}
          <tr>
            <td>{i + 1}</td><td>{p.power_pct}%</td><td>{p.speed_mm_s} mm/s</td>
            <td>{p.freq_khz} kHz</td><td>×{p.repeat}</td><td>{p.runs}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    <p class="est">Estimated time <b>{fmtTime(summary.estimate_s)}</b></p>
    {#if fanWarn}
      <p class="warn">TBK 958M: check the cooling fans before long jobs.</p>
    {/if}
    <p class="hint">Make sure the workpiece is in place and eye protection is on. Press Esc or Stop at any time to abort.</p>
    <div class="row">
      <button bind:this={cancelBtn} onclick={oncancel}>Cancel</button>
      <button class="fire" onclick={onfire} disabled={!ok}>Fire</button>
    </div>
  </div>
</div>

<style>
  .modal-bg { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.6); display: grid; place-items: center; z-index: 20; }
  .modal {
    width: 460px; max-width: 94vw; padding: 16px; background: var(--panel); border: 1px solid var(--accent);
    border-radius: 10px; display: flex; flex-direction: column; gap: 10px;
  }
  h3 { margin: 0; font-size: 14px; color: var(--accent); }
  table { border-collapse: collapse; width: 100%; font-variant-numeric: tabular-nums; }
  th { text-align: left; color: var(--muted); font-weight: 500; font-size: 11px; padding: 2px 6px; }
  td { padding: 3px 6px; border-top: 1px solid var(--border); }
  .est { margin: 0; }
  .warn { margin: 0; padding: 6px 8px; border: 1px solid #f0b429; border-radius: 6px; color: #f0b429; }
  .hint { margin: 0; color: var(--muted); font-size: 12px; }
  .row { display: flex; justify-content: flex-end; gap: 8px; }
  .fire { background: var(--accent); border-color: var(--accent); color: #fff; font-weight: 700; }
  .fire:hover:not(:disabled) { background: #ff7455; border-color: #ff7455; }
</style>
