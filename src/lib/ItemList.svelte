<script lang="ts">
  import { app, duplicateItem, removeItem } from './state.svelte'
</script>

<div class="list">
  <div class="head">Items <span class="count">{app.items.length}</span></div>
  {#if app.items.length === 0}
    <p class="empty">Nothing on the field yet. Open artwork or add text.</p>
  {/if}
  <ul>
    {#each app.items as it (it.id)}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li class:sel={it.id === app.selectedId} class:hidden={!it.visible} onclick={() => (app.selectedId = it.id)} role="option" aria-selected={it.id === app.selectedId} tabindex="-1">
        <button class="icon" title={it.visible ? 'Hide' : 'Show'} aria-label="Toggle visibility" onclick={(e) => { e.stopPropagation(); it.visible = !it.visible }}>
          {it.visible ? '◉' : '○'}
        </button>
        <span class="name" title={it.name}>{it.name}</span>
        <button class="icon" title="Duplicate" aria-label="Duplicate" onclick={(e) => { e.stopPropagation(); duplicateItem(it.id) }}>⧉</button>
        <button class="icon del" title="Delete" aria-label="Delete" onclick={(e) => { e.stopPropagation(); removeItem(it.id) }}>✕</button>
      </li>
    {/each}
  </ul>
</div>

<style>
  .list { display: flex; flex-direction: column; min-height: 0; height: 100%; }
  .head { padding: 10px 12px 6px; font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); }
  .count { margin-left: 4px; color: var(--text); }
  .empty { margin: 8px 12px; color: var(--muted); font-size: 12px; line-height: 1.4; }
  ul { list-style: none; margin: 0; padding: 0 6px; overflow-y: auto; }
  li { display: flex; align-items: center; gap: 2px; padding: 3px 4px; border-radius: 6px; cursor: default; border: 1px solid transparent; }
  li:hover { background: var(--hover); }
  li.sel { background: var(--select-bg); border-color: var(--select); }
  li.hidden .name { color: var(--muted); text-decoration: line-through; }
  .name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .icon { background: none; border: 0; color: var(--muted); width: 22px; height: 22px; border-radius: 4px; cursor: pointer; padding: 0; font-size: 12px; }
  .icon:hover { color: var(--text); background: var(--hover); }
  .del:hover { color: var(--danger); }
</style>
