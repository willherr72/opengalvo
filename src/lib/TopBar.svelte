<script lang="ts">
  import { app, errText, visibleItems } from './state.svelte'
  import * as dev from './device'
  import { fmtTime } from './device'
  import FireDialog from './FireDialog.svelte'
  import MachineDialog from './MachineDialog.svelte'
  import GridDialog from './GridDialog.svelte'
  import type { Item } from './types'
  import { toast } from './toastStore.svelte'

  let { version }: { version: string } = $props()

  let framing = $state(false)
  let outline = $state(false)
  let progress = $state<dev.Progress | null>(null)
  let pending = $state<dev.PendingFire<Item> | null>(null)
  let working = $state(false)
  let machineOpen = $state(false)
  let gridOpen = $state(false)
  /** Connect sent; waiting for the device to report connected or an error. */
  let connecting = $state(false)
  let connectTimer: ReturnType<typeof setTimeout> | undefined

  const st = $derived(app.status)
  const connected = $derived(st?.connected ?? false)
  const kind = $derived(st?.activity.kind ?? 'Idle')
  const active = $derived(kind !== 'Idle')
  const profile = $derived(st?.profile ?? app.machine.profile)
  const canMark = $derived(connected && (st?.watchdog ?? false) && kind === 'Idle' && app.items.some((i) => i.visible) && !machineOpen)
  const markWhy = $derived(
    !connected
      ? 'Connect to the laser first'
      : !st?.watchdog
        ? 'Safety watchdog is not running; firing and dry runs are disabled'
        : kind !== 'Idle'
          ? 'Another activity is running'
          : machineOpen
            ? 'Close the machine settings first'
          : !app.items.some((i) => i.visible)
            ? 'Nothing visible to mark'
            : '',
  )

  const frac = $derived.by(() => {
    if (!progress) return 0
    const f = progress.total_s > 0 ? Math.min(1, progress.sent_s / progress.total_s) : 0
    return Math.min(1, (Math.max(1, progress.pass) - 1 + f) / Math.max(1, progress.passes))
  })

  // ---- device events ----
  $effect(() => {
    let off: (() => void) | undefined
    let dead = false
    dev
      .listenDevice({
        progress: (p) => (progress = p),
        done: (d) => {
          progress = null
          toast('info', d.stopped ? 'Stopped' : 'Done')
          for (const w of d.warnings) toast('warning', w)
        },
        error: (m) => {
          progress = null
          endConnecting()
          framing = false
          frameSeq++
          clearTimeout(timer)
          toast('error', m)
        },
      })
      .then((f) => (dead ? f() : (off = f)))
    return () => {
      dead = true
      off?.()
    }
  })

  // ---- keep local frame/progress state in step with the device ----
  $effect(() => {
    const k = kind
    if (k === 'Idle') progress = null
    if (framing && (k === 'DryRun' || k === 'Firing' || (!connected && k === 'Idle'))) framing = false
  })

  // Connecting ends when the device reports connected (or on an error event).
  $effect(() => {
    if (connected) endConnecting()
  })

  // ---- framing ----
  let lastKey = ''
  let timer: ReturnType<typeof setTimeout> | undefined
  let frameSeq = 0

  async function sendFrame(): Promise<void> {
    const seq = ++frameSeq
    const items = visibleItems()
    lastKey = JSON.stringify([items, outline])
    try {
      const loops = await dev.frameLoops(items, outline)
      if (seq !== frameSeq || !framing) return
      await dev.frame(loops)
    } catch (e) {
      if (seq !== frameSeq) return
      framing = false
      toast('error', errText(e))
      dev.stopFrame().catch(() => {})
    }
  }

  async function toggleFrame() {
    if (framing) {
      framing = false
      frameSeq++
      clearTimeout(timer)
      await dev.stopFrame().catch((e) => toast('error', errText(e)))
    } else {
      framing = true
      await sendFrame()
    }
  }

  // Re-send loops 300 ms after any geometry change or mode switch while framing.
  $effect(() => {
    if (!framing) return
    const key = JSON.stringify([visibleItems(), outline])
    clearTimeout(timer)
    if (key === lastKey) return
    timer = setTimeout(() => void sendFrame(), 300)
    return () => clearTimeout(timer)
  })

  // ---- actions ----
  async function run<T>(fn: () => Promise<T>): Promise<T | undefined> {
    working = true
    try {
      return await fn()
    } catch (e) {
      toast('error', errText(e))
    } finally {
      working = false
    }
  }

  function endConnecting() {
    connecting = false
    clearTimeout(connectTimer)
  }

  async function doConnect() {
    if (connected) return void (await run(() => dev.disconnect()))
    connecting = true
    clearTimeout(connectTimer)
    // Fallback so the button never stays stuck if no event arrives.
    connectTimer = setTimeout(endConnecting, 20000)
    try {
      await dev.connect()
    } catch (e) {
      endConnecting()
      toast('error', errText(e))
    }
  }

  async function dryRun() {
    if (framing) await toggleFrame()
    await run(() => dev.dryRun(visibleItems()))
  }

  async function askFire() {
    if (framing) await toggleFrame()
    const items = visibleItems()
    const s = await run(() => dev.jobSummary(items))
    if (!s) return
    if (s.error) return void toast('error', s.error)
    pending = dev.pendingFire(s, items)
  }

  async function confirmFire() {
    const p = pending
    pending = null
    if (!p || !canMark) return
    await run(() => dev.fire(dev.confirmedItems(p)))
  }

  export async function stopAll() {
    framing = false
    frameSeq++
    clearTimeout(timer)
    try {
      await dev.stop()
    } catch (e) {
      toast('error', errText(e))
    }
  }

  function onKey(e: KeyboardEvent) {
    dev.onEscape(e, () => void stopAll())
  }
</script>

<svelte:window onkeydown={onKey} />

<header class="top">
  <span class="title">OpenGalvo</span>
  <span class="ver">v{version}</span>
  <span class="sep"></span>

  <button onclick={doConnect} disabled={working || connecting || (active && connected)} title={st?.message ?? ''}>
    <span class="dot" class:on={connected} class:err={!connected && !connecting && !!st?.message}></span>
    {connecting ? 'Connecting…' : connected ? 'Disconnect' : 'Connect'}
  </button>
  <span class="wd" class:ok={st?.watchdog} title={st?.watchdog ? 'Safety watchdog running' : 'Safety watchdog not running'}>
    <span class="dot" class:on={st?.watchdog} class:err={!st?.watchdog}></span> Watchdog
  </span>
  {#if !connected && st?.message}<span class="msg" title={st.message}>{st.message}</span>{/if}

  <span class="sep"></span>
  <button class:on={framing} aria-pressed={framing} onclick={toggleFrame}
    disabled={!connected || (active && !framing && kind !== 'Framing')}
    title={connected ? 'Trace the job bounds with the red pointer' : 'Connect to the laser first'}>
    Frame
  </button>
  <select bind:value={outline} aria-label="Frame mode" disabled={!connected}>
    <option value={false}>Bbox</option>
    <option value={true}>Outline</option>
  </select>
  <button onclick={dryRun} disabled={!canMark || working} title={markWhy || 'Trace the actual job path with the red pointer'}>Dry run</button>
  <button class="fire" onclick={askFire} disabled={!canMark || working} title={markWhy || 'Fire the laser (asks for confirmation)'}>Fire</button>
  <button class="stop" onclick={stopAll} title="Stop (Esc)">Stop</button>
  <span class="sep"></span>
  <button onclick={() => (gridOpen = true)}>Test grid…</button>
  <button onclick={() => (machineOpen = !pending)} disabled={!!pending}
    title={pending ? 'Answer the fire confirmation first' : 'Machine settings and calibration'}>Machine…</button>

  {#if progress && kind === 'Firing'}
    <div class="prog" title="Pass {progress.pass} of {progress.passes}">
      <div class="bar"><div class="fill" style:width="{frac * 100}%"></div></div>
      <span class="ptxt">Pass {progress.pass}/{progress.passes} · {fmtTime(progress.sent_s)}/{fmtTime(progress.total_s)}</span>
    </div>
  {:else if active}
    <span class="ptxt">{kind === 'Firing' ? 'Firing…' : kind === 'DryRun' ? 'Dry run…' : kind === 'Framing' ? 'Framing…' : kind}</span>
  {/if}
</header>

{#if machineOpen}<MachineDialog onclose={() => (machineOpen = false)} />{/if}
{#if gridOpen}<GridDialog onclose={() => (gridOpen = false)} />{/if}

{#if pending}
  <FireDialog summary={pending.summary} {profile} canFire={canMark} onfire={confirmFire} oncancel={() => (pending = null)} />
{/if}

<style>
  .top {
    position: relative; z-index: 40;
    display: flex; align-items: center; gap: 8px; min-height: 40px; padding: 0 14px;
    background: var(--panel); border-bottom: 1px solid var(--border);
  }
  .title { font-weight: 700; letter-spacing: 0.06em; color: var(--accent); }
  .ver { color: var(--muted); font-size: 12px; }
  .sep { width: 1px; height: 18px; background: var(--border); margin: 0 4px; }
  .dot { display: inline-block; width: 8px; height: 8px; border-radius: 50%; background: var(--border-strong); margin-right: 4px; }
  .dot.on { background: #3ddc84; }
  .dot.err { background: var(--danger); }
  .wd { color: var(--muted); font-size: 12px; }
  .msg { color: var(--danger); max-width: 34ch; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; }
  button.on { background: var(--select-bg); border-color: var(--select); }
  .fire { background: var(--accent); border-color: var(--accent); color: #fff; font-weight: 700; }
  .fire:hover:not(:disabled) { background: #ff7455; border-color: #ff7455; }
  .stop { border-color: var(--danger); color: var(--danger); font-weight: 700; }
  .prog { display: flex; align-items: center; gap: 8px; flex: 1; min-width: 160px; }
  .bar { flex: 1; height: 8px; background: var(--field); border: 1px solid var(--border); border-radius: 4px; overflow: hidden; }
  .fill { height: 100%; background: var(--accent); transition: width 0.15s linear; }
  .ptxt { color: var(--muted); font-size: 12px; white-space: nowrap; }
</style>
