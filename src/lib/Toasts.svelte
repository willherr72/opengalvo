<script lang="ts">
  import { dismissToast, toasts } from './toastStore.svelte'
</script>

<div class="toasts" aria-live="polite">
  {#each toasts.list as t (t.id)}
    <div class="toast {t.kind}" role={t.kind === 'info' ? 'status' : 'alert'}>
      <span class="msg">{t.text}</span>
      <button class="x" aria-label="Dismiss" onclick={() => dismissToast(t.id)}>✕</button>
    </div>
  {/each}
</div>

<style>
  .toasts { position: fixed; right: 14px; bottom: 14px; display: flex; flex-direction: column; gap: 8px; z-index: 30; max-width: 420px; }
  .toast {
    display: flex; gap: 8px; align-items: flex-start; padding: 8px 10px;
    background: var(--panel); border: 1px solid var(--border-strong); border-left-width: 4px; border-radius: 8px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.45);
  }
  .toast.error { border-left-color: var(--danger); }
  .toast.warning { border-left-color: #f0b429; }
  .toast.info { border-left-color: var(--select); }
  .msg { flex: 1; line-height: 1.4; overflow-wrap: anywhere; }
  .x { border: 0; background: none; padding: 0 4px; color: var(--muted); }
</style>
