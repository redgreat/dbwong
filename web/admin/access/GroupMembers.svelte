<script>
  import { untrack } from 'svelte';
  import { environment } from '../../shared/display.js';
  let { connections, initial = [] } = $props();
  let selected = $state(new Set(untrack(() => initial)));
  let query = $state('');
  const shown = $derived(connections.filter(row =>
    [row.name,row.engine,environment(row.environment)].some(text => text.toLowerCase().includes(query.trim().toLowerCase()))
  ));
  function toggle(id, checked) {
    const next = new Set(selected);
    if (checked) next.add(id); else next.delete(id);
    selected = next;
  }
</script>

<fieldset>
  <legend>组内连接 · 已选 {selected.size} 项</legend>
  <input aria-label="筛选组内连接" placeholder="按名称、引擎或环境筛选" bind:value={query}>
  <div class="members">
    {#each shown as row (row.id)}
      <label><input type="checkbox" checked={selected.has(row.id)} onchange={(event) => toggle(row.id,event.currentTarget.checked)}>
        <span>{row.name}</span><small>{row.engine} · {environment(row.environment)}</small>
      </label>
    {:else}<p>暂无匹配连接</p>{/each}
  </div>
  {#each [...selected] as id (id)}<input type="hidden" name="member" value={id}>{/each}
</fieldset>

<style>
  fieldset { grid-column:1/-1; border:0; min-width:0; padding:0; margin:0; }
  legend { margin-bottom:8px; }
  fieldset > input { width:100%; }
  .members { display:grid; align-content:start; max-height:240px; overflow:auto; border:1px solid var(--line); border-radius:8px; margin-top:8px; }
  .members label { display:flex; align-items:center; gap:10px; padding:8px 12px; margin:0; }
  .members label + label { border-top:1px solid var(--line); }
  .members input { width:16px; min-height:16px; height:16px; margin:0; }
  .members small { margin-inline-start:auto; color:var(--muted); }
  .members p { padding:8px 12px; }
</style>
