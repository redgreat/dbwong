<script>
  import { onMount } from 'svelte';
  import { api } from '../shared/api.js';
  import Modal from '../shared/components/Modal.svelte';
  import { quickOpenOpen } from './quickOpen.js';

  let { connections = [], activeConnectionId = '', onOpenConnection, onOpenObject, onOpenScript, onAction } = $props();
  let term = $state('');
  let connectionRows = $state([]);
  let objectRows = $state([]);
  let scriptRows = $state([]);
  let loading = $state(false);
  let selected = $state(0);
  let timer = 0;
  let requestId = 0;
  let input = $state();

  onMount(() => {
    input?.focus();
    return () => clearTimeout(timer);
  });

  const GLOBAL_ACTIONS = [
    { key: 'action:new-query', label: '新建 SQL 标签', kind: 'actions' },
    { key: 'action:close-all', label: '关闭所有标签', kind: 'actions' },
  ];

  const groups = $derived([
    { key: 'connections', label: '连接', rows: connectionRows },
    { key: 'objects', label: '对象', rows: objectRows },
    { key: 'scripts', label: '脚本', rows: scriptRows },
    {
      key: 'actions',
      label: '动作',
      rows: GLOBAL_ACTIONS.filter(
        (row) => !term.trim() || row.label.toLowerCase().includes(term.trim().toLowerCase()),
      ),
    },
  ]);
  const flat = $derived(groups.flatMap((group) => group.rows));

  const empty = $derived(!loading && term.trim() && !flat.length);

  function close() {
    quickOpenOpen.set(false);
  }

  function reset() {
    term = '';
    connectionRows = [];
    objectRows = [];
    scriptRows = [];
    selected = 0;
  }

  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(() => void run(), 200);
  }

  async function run() {
    const needle = term.trim().toLowerCase();
    if (!needle) {
      reset();
      return;
    }
    const id = ++requestId;
    loading = true;
    const safe = (promise) => promise.catch(() => null);
    const [scriptPage, objectResult] = await Promise.all([
      safe(api('/api/scripts')),
      activeConnectionId
        ? safe(api('/api/connections/metadata', { kind: 'search', connection: activeConnectionId, term: needle }))
        : Promise.resolve(null),
    ]);
    if (id !== requestId) return;
    connectionRows = connections
      .filter((row) => row.name.toLowerCase().includes(needle) || row.engine.toLowerCase().includes(needle))
      .slice(0, 20)
      .map((row) => ({ ...row, key: row.id, kind: 'connections' }));
    scriptRows = (scriptPage?.entries ?? [])
      .filter((row) => row.title.toLowerCase().includes(needle) || row.engine.toLowerCase().includes(needle))
      .slice(0, 20)
      .map((row) => ({ ...row, key: row.id, kind: 'scripts' }));
    objectRows = (objectResult?.rows ?? [])
      .map(([schema, object, type]) => ({ schema, object, type, key: `${schema}.${object}`, kind: 'objects' }))
      .slice(0, 40);
    selected = 0;
    loading = false;
  }

  async function activate(row) {
    if (row.kind === 'actions') {
      close();
      reset();
      onAction?.(row.key);
    } else if (row.kind === 'connections') {
      close();
      reset();
      onOpenConnection?.(row);
    } else if (row.kind === 'objects') {
      const connection = connections.find((item) => item.id === activeConnectionId);
      if (!connection) return;
      close();
      reset();
      onOpenObject?.(connection, row.schema, row.object);
    } else if (row.kind === 'scripts') {
      const connection = connections.find((item) => item.engine === row.engine);
      if (!connection) return;
      const latest = await api(`/api/scripts/${row.id}/latest`).catch(() => null);
      close();
      reset();
      onOpenScript?.(connection.id, {
        id: row.id, title: row.title, engine: row.engine,
        body: latest?.body ?? '', cloud: latest?.cloud ?? null,
      });
    }
  }

  function onKey(event) {
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      selected = Math.min(selected + 1, flat.length - 1);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      selected = Math.max(selected - 1, 0);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const row = flat[selected];
      if (row) void activate(row);
    }
  }

  function rowLabel(row, group) {
    if (group === 'actions') return { title: row.label, detail: '动作' };
    if (group === 'connections') return { title: row.name, detail: `${row.engine} · ${row.environment}` };
    if (group === 'objects') return { title: `${row.schema}.${row.object}`, detail: row.type };
    return { title: row.title, detail: row.engine };
  }
</script>

{#if $quickOpenOpen}
  <Modal title="命令面板" wide close={close}>
    <div class="quick-open">
      <input bind:this={input} bind:value={term} oninput={schedule} onkeydown={onKey}
        aria-label="搜索连接、对象或脚本" placeholder="搜索连接、对象或脚本…">
      {#if loading}<p role="status">正在搜索…</p>{/if}
      {#if empty}<p class="quick-open-empty">没有匹配的结果</p>{/if}
      {#each groups as group (group.key)}
        {@const offset = groups.slice(0, groups.indexOf(group)).reduce((sum, item) => sum + item.rows.length, 0)}
        {#if group.rows.length}
          <div class="quick-open-group">
            <h3>{group.label}</h3>
            {#each group.rows as row, index (row.key)}
              {@const label = rowLabel(row, group.key)}
              <button type="button" class="quick-open-row" class:active={offset + index === selected}
                onmouseenter={() => { selected = offset + index; }} onclick={() => void activate(row)}>
                <span>{label.title}</span><small>{label.detail}</small>
              </button>
            {/each}
          </div>
        {/if}
      {/each}
    </div>
  </Modal>
{/if}

<style>
  .quick-open{display:grid;gap:10px;align-content:start}
  .quick-open input{font-size:14px;min-height:38px}
  .quick-open-empty,.quick-open p{color:var(--muted);font-size:12px;margin:0}
  .quick-open-group{display:grid;gap:2px}
  .quick-open-group h3{font-size:12px;font-weight:600;color:var(--muted);margin:4px 0 2px}
  .quick-open-row{display:flex;align-items:center;justify-content:space-between;gap:10px;width:100%;padding:7px 9px;border:0;border-radius:7px;background:transparent;font:inherit;text-align:left}
  .quick-open-row:hover,.quick-open-row.active{background:var(--soft)}
  .quick-open-row small{color:var(--muted);font-size:11px;white-space:nowrap}
</style>
