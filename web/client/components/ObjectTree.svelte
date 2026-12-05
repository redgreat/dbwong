<script>
  import { onMount, tick, untrack } from 'svelte';
  import { api } from '../../shared/api.js';
  import { loadVisibleNamespaces, saveVisibleNamespaces } from '../visibleNamespaces.js';
  import { loadExpandedNamespaces, saveExpandedNamespaces, loadCollapsedGroups, saveCollapsedGroups } from '../treeExpansion.js';
  import Modal from '../../shared/components/Modal.svelte';

  let { connection, onObject, onQuery, onCopy, activeObject, canBrowse } = $props();
  let schemas = $state(null);
  let expanded = $state({});
  let error = $state('');
  let loading = $state(false);
  let objectMenu = $state(null);
  let filterOpen = $state(false);
  let visible = $state(loadVisibleNamespaces(connection.id));
  let collapsed = $state(new Set(loadCollapsedGroups(connection.id)));
  function toggleGroup(name) {
    const next = new Set(collapsed);
    if (next.has(name)) next.delete(name);
    else next.add(name);
    collapsed = next;
    saveCollapsedGroups(connection.id, [...next]);
  }
  let hydrated = $state(false);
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

  // 展平当前可见行，供键盘上下移动与左右展开/收起使用。
  const rows = $derived.by(() => {
    const list = [];
    for (const schema of shown) {
      list.push({key: `schema:${schema}`, schema});
      const entry = expanded[':' + schema];
      if (!entry) continue;
      for (const [, objects] of groups(entry.objects)) {
        for (const [object] of objects) list.push({key: `object:${schema}.${object}`, schema, object});
      }
    }
    return list;
  });

  function focusRow(index) {
    const key = rows[index]?.key;
    if (!key) return;
    tree?.querySelector(`[data-row-key="${CSS.escape(key)}"]`)?.focus();
  }

  function onTreeKey(event) {
    if (!['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Enter', ' '].includes(event.key)) return;
    const target = event.target;
    if (!(target instanceof HTMLElement) || !target.dataset.rowKey) return;
    const index = rows.findIndex((row) => row.key === target.dataset.rowKey);
    if (index < 0) return;
    event.preventDefault();
    const row = rows[index];
    if (event.key === 'ArrowDown') focusRow(Math.min(index + 1, rows.length - 1));
    else if (event.key === 'ArrowUp') focusRow(Math.max(index - 1, 0));
    else if (event.key === 'ArrowRight' && !row.object) {
      if (!expanded[':' + row.schema]) void expand(row.schema);
    } else if (event.key === 'ArrowLeft') {
      if (row.object) focusRow(rows.findIndex((item) => item.key === `schema:${row.schema}`));
      else if (expanded[':' + row.schema]) toggle(row.schema);
    } else if (event.key === 'Enter' || event.key === ' ') target.click();
  }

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
      const available = schemas.map(([name]) => name);
      for (const schema of loadExpandedNamespaces(connection.id).filter((name) => available.includes(name))) {
        void expand(schema);
      }
    } catch (failure) { error = failure.message; }
    finally {
      loading = false;
      hydrated = true;
    }
  }

  // 展开状态按连接持久化，下次进入自动恢复。首次加载完成前不写，避免覆盖已保存状态。
  $effect(() => {
    if (!hydrated) return;
    saveExpandedNamespaces(connection.id, Object.keys(expanded).map((key) => key.slice(1)));
  });

  async function expand(schema) {
    const key = ':' + schema;
    expanded[key] = { loading: true, objects: [], routines: [], error: '' };
    const entry = expanded[key];
    try {
      [entry.objects, entry.routines] = await Promise.all([
        browse('objects', schema).then((response) => response.rows),
        browse('routines', schema).then((response) => response.rows).catch(() => []),
      ]);
    }
    catch (failure) { entry.error = failure.message; }
    finally { entry.loading = false; }
  }

  // 例程定义只读展示，弹窗内可选中复制，不提供执行入口。
  let routineView = $state(null);
  let routineRequest = 0;
  async function openRoutine(schema, name, kind) {
    const id = ++routineRequest;
    routineView = { id, schema, name, kind, body: '', error: '', loading: true };
    try {
      const response = await api('/api/connections/metadata', { kind: 'routine_definition', connection: connection.id, schema, object: name });
      if (id === routineRequest && routineView) routineView.body = response.rows.map(([text]) => text ?? '').join('\n\n');
    } catch (failure) {
      if (id === routineRequest && routineView) routineView.error = failure.message;
    } finally {
      if (id === routineRequest && routineView) routineView.loading = false;
    }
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
  const icons = {
    schema: '<ellipse cx="12" cy="6" rx="7" ry="3"/><path d="M5 6v12c0 1.7 3.1 3 7 3s7-1.3 7-3V6"/>',
    table: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M9 9v11"/>',
    view: '<path d="M3 5h18v14H3z"/><path d="M7 12h10"/>',
    other: '<rect x="4" y="4" width="16" height="16" rx="2"/>',
  };
  const iconFor = (type) => icons[/view/i.test(type) ? 'view' : /table/i.test(type) ? 'table' : 'other'];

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
  <div class="object-tree" bind:this={tree} onkeydown={onTreeKey}>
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
    {#if !schemas && !loading && !error}<p class="object-hint">尚未展开对象，点击「展开对象」加载命名空间。</p>{/if}
    {#if error}<p role="alert">{error} <button class="secondary" type="button" disabled={loading} onclick={load}>重试</button></p>{/if}
    {#if schemas?.length === 0}<p>没有可浏览的命名空间。</p>{/if}
    {#if visible && !shown.length}<p>当前筛选未显示任何命名空间。</p>{/if}
    {#each shown as schema (schema)}
      <div>
        <button class="secondary" data-row-key={'schema:' + schema} aria-expanded={!!expanded[':' + schema]} onclick={() => toggle(schema)}>
          <svg class="object-icon" viewBox="0 0 24 24" aria-hidden="true">{@html icons.schema}</svg>{schema}</button>
        {#if expanded[':' + schema]}
          <div class="tree-children">
            {#if expanded[':' + schema].loading}<p>加载中…</p>
            {:else if expanded[':' + schema].error}<p role="alert">{expanded[':' + schema].error}</p>
            {:else if !expanded[':' + schema].objects.length}<p>该命名空间暂无对象。</p>{/if}
            {#each groups(expanded[':' + schema].objects) as [group, objects] (group)}
              <button type="button" class="object-kind" aria-expanded={!collapsed.has(group)} onclick={() => toggleGroup(group)}>
                <svg class="object-icon" viewBox="0 0 24 24" aria-hidden="true">{@html icons[group === '表' ? 'table' : group === '视图' ? 'view' : 'other']}</svg>{group} · {objects.length}{collapsed.has(group) ? ' ▸' : ' ▾'}
              </button>
              {#if !collapsed.has(group)}
              {#each objects as [object, kind] (object)}
                <div class="object-row">
                  <button class="secondary" data-row-key={'object:' + schema + '.' + object} title={kind}
                    aria-pressed={activeObject?.schema === schema && activeObject?.object === object}
                    onclick={() => { objectMenu = null; onObject(schema, object); }}>
                    <svg class="object-icon" viewBox="0 0 24 24" aria-hidden="true">{@html iconFor(kind)}</svg>{object}</button>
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
              {/if}
            {/each}
            {#if expanded[':' + schema].routines?.length}
              <button type="button" class="object-kind" aria-expanded={!collapsed.has('例程')} onclick={() => toggleGroup('例程')}>
                <svg class="object-icon" viewBox="0 0 24 24" aria-hidden="true">{@html icons.other}</svg>例程 · {expanded[':' + schema].routines.length}{collapsed.has('例程') ? ' ▸' : ' ▾'}
              </button>
              {#if !collapsed.has('例程')}
                {#each expanded[':' + schema].routines as [name, kind] (name + ':' + kind)}
                  <div class="object-row">
                    <button class="secondary" title={kind === 'PROCEDURE' ? '存储过程（只读查看定义）' : '函数（只读查看定义）'}
                      onclick={() => { objectMenu = null; void openRoutine(schema, name, kind); }}>
                      <svg class="object-icon" viewBox="0 0 24 24" aria-hidden="true">{@html icons.other}</svg>{name}</button>
                  </div>
                {/each}
              {/if}
            {/if}
          </div>
        {/if}
      </div>
    {/each}
  </div>
{/if}

{#if routineView}
  <Modal title={(routineView.kind === 'PROCEDURE' ? '存储过程 ' : '函数 ') + routineView.schema + '.' + routineView.name + '（只读）'} wide
    close={() => { routineView = null; }}>
    {#if routineView.loading}<p role="status">正在读取定义…</p>{/if}
    {#if routineView.error}<p role="alert">{routineView.error}</p>{/if}
    {#if !routineView.loading && !routineView.error}<pre class="cell-detail">{routineView.body || '（数据库未返回定义，可能缺少查看权限）'}</pre>{/if}
    <div class="row-actions">
      <button class="secondary" type="button" disabled={!routineView.body}
        onclick={() => { void navigator.clipboard.writeText(routineView.body); }}>复制</button>
      <button class="secondary" type="button" onclick={() => { routineView = null; }}>关闭</button>
    </div>
  </Modal>
{/if}
