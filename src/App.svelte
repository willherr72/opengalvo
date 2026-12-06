<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { open, save } from '@tauri-apps/plugin-dialog'
  import Canvas from './lib/Canvas.svelte'
  import ItemList from './lib/ItemList.svelte'
  import { addItem, allItems, app, errText, initState, notify, setItems } from './lib/state.svelte'
  import type { Item, Project } from './lib/types'

  let version = $state('...')
  let canvas: ReturnType<typeof Canvas> | undefined = $state()

  // dialogs
  let widthAsk = $state<{ path: string; width: number } | null>(null)
  let textAsk = $state<{ text: string; family: string; size: number } | null>(null)
  let families = $state<string[]>([])
  let busy = $state(false)

  $effect(() => {
    invoke<string>('app_version')
      .then((v) => (version = v))
      .catch(() => (version = 'unavailable'))
    let off: (() => void) | undefined
    initState().then((f) => (off = f))
    invoke<string[]>('list_font_families').then((f) => (families = f)).catch(() => {})
    return () => off?.()
  })

  async function guard<T>(fn: () => Promise<T>): Promise<T | undefined> {
    busy = true
    notify(null)
    try {
      return await fn()
    } catch (e) {
      notify(errText(e))
    } finally {
      busy = false
    }
  }

  async function openArtwork() {
    const path = await open({
      multiple: false,
      filters: [{ name: 'Artwork', extensions: ['png', 'jpg', 'jpeg', 'bmp', 'svg'] }],
    })
    if (typeof path !== 'string') return
    if (/\.svg$/i.test(path)) await importPath(path, 40)
    else widthAsk = { path, width: 40 }
  }

  async function importPath(path: string, width: number) {
    await guard(async () => addItem(await invoke<Item>('import_file', { path, widthMm: width })))
  }

  async function confirmWidth() {
    const a = widthAsk
    if (!a) return
    if (!(a.width > 0 && a.width <= app.machine.field_mm)) {
      notify(`Width must be between 0 and ${app.machine.field_mm} mm`)
      return
    }
    widthAsk = null
    await importPath(a.path, a.width)
  }

  function startText() {
    textAsk = { text: '', family: textAsk?.family ?? families[0] ?? '', size: textAsk?.size ?? 10 }
  }

  async function confirmText() {
    const a = textAsk
    if (!a) return
    if (!(a.size > 0)) return notify('Size must be above 0 mm')
    textAsk = null
    await guard(async () =>
      addItem(await invoke<Item>('add_text', { text: a.text, family: a.family, sizeMm: a.size })),
    )
  }

  async function openProject() {
    const path = await open({ multiple: false, filters: [{ name: 'OpenGalvo project', extensions: ['ogproj'] }] })
    if (typeof path !== 'string') return
    await guard(async () => {
      const p = await invoke<Project>('open_project', { path })
      setItems(p.items)
    })
  }

  async function saveProject() {
    const path = await save({
      defaultPath: 'untitled.ogproj',
      filters: [{ name: 'OpenGalvo project', extensions: ['ogproj'] }],
    })
    if (!path) return
    await guard(async () => {
      await invoke('save_project', { path, project: { version: 1, items: allItems() } satisfies Project })
    })
  }

  function onModalKey(e: KeyboardEvent, ok: () => void, cancel: () => void) {
    if (e.key === 'Enter') ok()
    else if (e.key === 'Escape') cancel()
  }
</script>

<div class="shell">
  <!-- TASK 6 SLOT: top bar (connection, Frame, Dry run, Fire, Stop) -->
  <header class="top-slot" id="top-slot">
    <span class="title">OpenGalvo</span>
    <span class="ver">v{version}</span>
  </header>

  <main>
    <aside class="items"><ItemList /></aside>

    <section class="canvas-pane">
      <div class="toolbar">
        <button onclick={openArtwork} disabled={busy}>Open artwork…</button>
        <button onclick={startText} disabled={busy}>Add text…</button>
        <span class="sep"></span>
        <button onclick={openProject} disabled={busy}>Open project</button>
        <button onclick={saveProject} disabled={busy || app.items.length === 0}>Save project</button>
        <span class="sep"></span>
        <button onclick={() => canvas?.centreSelection()} disabled={!app.selectedId}>Centre</button>
        <label class="check"><input type="checkbox" bind:checked={app.showHatch} /> Hatch preview</label>
        <span class="grow"></span>
        {#if app.notice}
          <span class="notice" title={app.notice}>{app.notice}</span>
          <button class="x" aria-label="Dismiss" onclick={() => notify(null)}>✕</button>
        {/if}
      </div>
      <Canvas bind:this={canvas} />
    </section>

    <!-- TASK 6 SLOT: right-hand settings panel -->
    <aside class="settings-slot" id="settings-slot"></aside>
  </main>
</div>

{#if widthAsk}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-bg" onkeydown={(e) => onModalKey(e, confirmWidth, () => (widthAsk = null))}>
    <div class="modal">
      <h3>Image width</h3>
      <p class="hint">Rasters are traced; set the width the artwork should have on the field.</p>
      <label>Width (mm) <input type="number" min="1" step="1" bind:value={widthAsk.width} /></label>
      <div class="row">
        <button onclick={() => (widthAsk = null)}>Cancel</button>
        <button class="primary" onclick={confirmWidth}>Import</button>
      </div>
    </div>
  </div>
{/if}

{#if textAsk}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-bg" onkeydown={(e) => onModalKey(e, confirmText, () => (textAsk = null))}>
    <div class="modal">
      <h3>Add text</h3>
      <label>Text <input type="text" bind:value={textAsk.text} /></label>
      <label>Font
        <select bind:value={textAsk.family}>
          {#each families as f (f)}<option value={f}>{f}</option>{/each}
        </select>
      </label>
      <label>Size (mm) <input type="number" min="1" step="1" bind:value={textAsk.size} /></label>
      <div class="row">
        <button onclick={() => (textAsk = null)}>Cancel</button>
        <button class="primary" onclick={confirmText} disabled={!textAsk.text.trim()}>Add</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .shell { display: flex; flex-direction: column; height: 100%; }
  .top-slot {
    display: flex; align-items: center; gap: 10px; min-height: 40px;
    padding: 0 14px; background: var(--panel); border-bottom: 1px solid var(--border);
  }
  .title { font-weight: 700; letter-spacing: 0.06em; color: var(--accent); }
  .ver { color: var(--muted); font-size: 12px; }
  main { flex: 1; display: flex; min-height: 0; }
  .items { width: 210px; background: var(--panel); border-right: 1px solid var(--border); min-height: 0; }
  .canvas-pane { flex: 1; display: flex; flex-direction: column; min-width: 0; }
  .toolbar {
    display: flex; align-items: center; gap: 6px; padding: 6px 10px;
    border-bottom: 1px solid var(--border); background: var(--panel);
  }
  .sep { width: 1px; height: 18px; background: var(--border); margin: 0 4px; }
  .grow { flex: 1; }
  .check { display: flex; align-items: center; gap: 5px; color: var(--muted); margin-left: 4px; }
  .check input { padding: 0; accent-color: var(--accent); }
  .notice { color: var(--accent); max-width: 40ch; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .x { border: 0; background: none; padding: 2px 6px; color: var(--muted); }
  .settings-slot { width: 320px; background: var(--panel); border-left: 1px solid var(--border); overflow-y: auto; }
  .settings-slot:empty { display: none; }

  .modal-bg { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); display: grid; place-items: center; z-index: 10; }
  .modal {
    width: 320px; padding: 16px; background: var(--panel); border: 1px solid var(--border-strong);
    border-radius: 10px; display: flex; flex-direction: column; gap: 10px;
  }
  .modal h3 { margin: 0; font-size: 14px; }
  .modal .hint { margin: 0; color: var(--muted); font-size: 12px; }
  .modal label { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 12px; }
  .modal input, .modal select { width: 100%; }
  .row { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .primary { background: var(--select); border-color: var(--select); color: #06101c; font-weight: 600; }
  .primary:hover:not(:disabled) { background: #6cb2ff; }
</style>
