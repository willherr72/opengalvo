<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'

  let version = $state('...')

  $effect(() => {
    invoke<string>('app_version')
      .then((v) => (version = v))
      .catch(() => (version = 'unavailable'))
  })
</script>

<div class="shell">
  <header>
    <span class="title">OpenGalvo</span>
    <span class="ver">v{version}</span>
  </header>
  <main>
    <section class="canvas">Canvas</section>
    <aside class="settings">Settings</aside>
  </main>
</div>

<style>
  .shell { display: flex; flex-direction: column; height: 100%; }
  header {
    display: flex; align-items: baseline; gap: 10px;
    padding: 8px 14px; background: var(--panel); border-bottom: 1px solid var(--border);
  }
  .title { font-weight: 700; letter-spacing: 0.04em; color: var(--accent); }
  .ver { color: var(--muted); font-size: 12px; }
  main { flex: 1; display: flex; min-height: 0; }
  .canvas { flex: 1; display: grid; place-items: center; color: var(--muted); }
  .settings {
    width: 320px; padding: 14px; background: var(--panel);
    border-left: 1px solid var(--border); color: var(--muted);
  }
</style>
