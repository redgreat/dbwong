<script>
  import { onMount, tick, untrack } from 'svelte';
  import { api } from '../../shared/api.js';
  import { loadVisibleNamespaces, saveVisibleNamespaces } from '../visibleNamespaces.js';

  let { connection, onObject, onQuery, onCopy, activeObject, canBrowse } = $props();
  let schemas = $state(null);
  let expanded = $state({});
  let error = $state('');
  let loading = $state(false);
  let objectMenu = $state(null);
  let filterOpen = $state(false);
  let visible = $state(loadVisibleNamespaces(connection.id));
  let searchTerm = $state('');
  let results = $state([]);
  let searching = $state(false);
  let searchError = $state('');
  let searchOpen = $state(false);
  let requestId = 0;
  let timer = 0;
  let tree = $state();

  const names = $derived((schemas ?? []).map(([name]) => name));
  const shown = $derived(visible ? names.filter((name) => visible.has(name)) : names);
  const summary = $derived(visible ? `${visible.size}/${names.length}` : '');

  function groups(objects) {
    const found = new Map();
    for (const [name, type] of objects) {
      const kind = /view/i.test(type) ? '视图' : /table/i.test(type) ? '表' : '其他对象';
      if (!found.has(kind)) found.set(kind, []);
      found.get(kind).push([name,type]);
    }
    return [...found];
  }

  async function browse(kind, schema) {
    return api('/api/connections/metadata', { connection: connection.id, kind, schema });
  }

  $effect(() => { if (canBrowse) untrack(() => { if (!schemas && !loading) void load(); }); });

  async function load() {
    if (loading) return;
    loading = true;
    error = '';
    try {
      schemas = (await browse('namespaces')).rows;
      expanded = {};
      objectMenu = null;
    } catch (failure) { error = failure.message; }
    finally { loading = false; }
  }

  async function expand(schema) {
    const key = ':' + schema;
    expanded[key] = { loading: true, objects: [], error: '' };
    const entry = expanded[key];
    try { entry.objects = (await browse('objects', schema)).rows; }
    catch (failure) { entry.error = failure.message; }
    finally { entry.loading = false; }
  }

  function toggle(schema) {
    if (expanded[':' + schema]) delete expanded[':' + schema];
    else void expand(schema);
  }

  function collapseAll() {
    expanded = {};
    objectMenu = null;
  }

  function toggleVisible(schema) {
    const next = new Set(visible ?? names);
    if (next.has(schema)) next.delete(schema);
    else next.add(schema);
    visible = next.size === names.length ? null : next;
    saveVisibleNamespaces(connection.id, visible);
  }

  function selectAll() {
    visible = null;
    saveVisibleNamespaces(connection.id, null);
  }

  function clearAll() {
    visible = new Set();
    saveVisibleNamespaces(connection.id, visible);
  }

  async function locate() {
    if (!activeObject) return;
    const {schema,object} = activeObject;
    if (visible && !visible.has(schema)) {
      visible = new Set([...visible, schema]);
      saveVisibleNamespaces(connection.id, visible);
    }
    if (!expanded[':' + schema] || expanded[':' + schema].error) await expand(schema);
    if (activeObject?.schema !== schema || activeObject?.object !== object) return;
    await tick();
    const target = tree?.querySelector('.object-row > [aria-pressed="true"]');
    target?.scrollIntoView({block:'nearest'});
    target?.focus({preventScroll:true});
  }

  const typeLabel = (type) => /view/i.test(type) ? '视图' : /table/i.test(type) ? '表' : '其他对象';

  function scheduleSearch() {
    clearTimeout(timer);
    const term = searchTerm.trim();
    searchOpen = true;
    if (!term) {
      results = [];
      searchError = '';
      return;
    }
    timer = setTimeout(() => void runSearch(term), 250);
  }

  async function runSearch(term) {
    const id = ++requestId;
    searching = true;
    searchError = '';
    try {
      const response = await api('/api/connections/metadata', {
        kind: 'search', connection: connection.id, term,
      });
      if (id === requestId) {
        results = response.rows.map(([schema, object, type]) => ({schema, object, type}));
      }
    } catch (failure) {
      if (id === requestId) searchError = failure.message;
    } finally {
      if (id === requestId) searching = false;
    }
  }

  function choose(row) {
    searchTerm = '';
    results = [];
    searchOpen = false;
    if (visible && !visible.has(row.schema)) {
      visible = new Set([...visible, row.schema]);
      saveVisibleNamespaces(connection.id, visible);
    }
    onObject(row.schema, row.object);
  }

  function onSearchKey(event) {
    if (event.key === 'Escape') {
      searchOpen = false;
      results = [];
    } else if (event.key === 'Enter' && results.length) {
      event.preventDefault();
      choose(results[0]);
    }
  }

  onMount(() => {
    const handler = (event) => {
      if (!searchOpen) return;
      if (!(event.target instanceof Element) || !event.target.closest('.object-search')) searchOpen = false;
    };
    window.addEventListener('click', handler);
    return () => {
      window.removeEventListener('click', handler);
      clearTimeout(timer);
    };
  });
</script>

{#if canBrowse}
  <div class="object-tree" bind:this={tree}>
    <div class="object-tools">
      <button class="secondary" disabled={loading} onclick={load}>{schemas ? '刷新对象' : '展开对象'}</button>
      {#if activeObject}<button class="secondary" disabled={loading || expanded[':' + activeObject.schema]?.loading} onclick={locate}>定位当前对象</button>{/if}
      {#if names.length}
        <button class="secondary" aria-expanded={filterOpen} onclick={() => { filterOpen = !filterOpen; }}>可见范围 {summary}</button>
        <button class="secondary" disabled={!Object.keys(expanded).length} onclick={collapseAll}>全部折叠</button>
      {/if}
    </div>
    {#if filterOpen && names.length}
      <div class="object-visible">
        <div class="object-visible-head">
          <span>显示命名空间</span>
          <button class="secondary" type="button" onclick={selectAll}>全选</button>
          <button class="secondary" type="button" onclick={clearAll}>清空</button>
        </div>
        <div class="object-visible-list">
          {#each names as schema (schema)}
            <label><input type="checkbox" checked={!visible || visible.has(schema)} onchange={() => toggleVisible(schema)}>{schema}</label>
          {/each}
        </div>
      </div>
    {/if}
    <div class="object-search">
      <input aria-label="搜索全部对象" placeholder="搜索全部对象" bind:value={searchTerm}
        oninput={scheduleSearch} onkeydown={onSearchKey} onfocus={() => { searchOpen = true; }}>
      {#if searchOpen}
        <div class="object-search-results">
          {#if searching}<p role="status">正在搜索…</p>{/if}
          {#if searchError}<p role="alert">{searchError}</p>{/if}
          {#if !searching && !searchError && searchTerm.trim() && !results.length}<p>没有匹配对象</p>{/if}
          {#each results as row (row.schema + '.' + row.object)}
            <button type="button" onclick={() => choose(row)}>
              <span>{row.schema}.{row.object}</span><small>{typeLabel(row.type)}</small>
            </button>
          {/each}
        </div>
      {/if}
    </div>
    {#if loading}<p role="status">正在加载对象…</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#if schemas?.length === 0}<p>没有可浏览的命名空间。</p>{/if}
    {#if visible && !shown.length}<p>当前筛选未显示任何命名空间。</p>{/if}
    {#each shown as schema (schema)}
      <div>
        <button class="secondary" aria-expanded={!!expanded[':' + schema]} onclick={() => toggle(schema)}>{schema}</button>
        {#if expanded[':' + schema]}
          <div class="tree-children">
            {#if expanded[':' + schema].loading}<p>加载中…</p>
            {:else if expanded[':' + schema].error}<p role="alert">{expanded[':' + schema].error}</p>
            {:else if !expanded[':' + schema].objects.length}<p>暂无对象</p>{/if}
            {#each groups(expanded[':' + schema].objects) as [group, objects] (group)}
              <small class="object-kind">{group} · {objects.length}</small>
              {#each objects as [object, kind] (object)}
                <div class="object-row">
                  <button class="secondary" title={kind}
                    aria-pressed={activeObject?.schema === schema && activeObject?.object === object}
                    onclick={() => { objectMenu = null; onObject(schema, object); }}>{object}</button>
                  <button class="secondary" aria-label={'操作 ' + object}
                    aria-expanded={objectMenu?.schema === schema && objectMenu?.object === object}
                    onclick={() => { objectMenu = objectMenu?.schema === schema && objectMenu?.object === object ? null : {schema, object}; }}>⋯</button>
                </div>
                {#if objectMenu?.schema === schema && objectMenu?.object === object}
                  <div class="object-actions">
                    <button class="secondary" onclick={() => { objectMenu = null; onQuery(schema, object); }}>新建查询草稿</button>
                    <button class="secondary" onclick={() => { objectMenu = null; onCopy(schema, object); }}>复制限定对象名</button>
                  </div>
                {/if}
              {/each}
            {/each}
          </div>
        {/if}
      </div>
    {/each}
  </div>
{/if}
