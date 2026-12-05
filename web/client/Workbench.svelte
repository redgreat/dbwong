<script>
  import { onMount } from 'svelte';
  import { environment, environmentTone } from '../shared/display.js';
  import { api } from '../shared/api.js';
  import { clientSurface } from './clientBus.js';
  import { CONNECTION_SORTS, loadConnectionSort, saveConnectionSort, sortConnections } from './connectionSort.js';
  import { GRID_DENSITIES, TAB_COLORS, loadGridDensity, loadTabColors, saveGridDensity, saveTabColors } from './gridDensity.js';
  import { dangerousReasons } from './dangerousSql.js';
  import Modal from '../shared/components/Modal.svelte';
  import ObjectTree from './components/ObjectTree.svelte';
  import SqlEditor from './components/SqlEditor.svelte';
  import TableData from './components/TableData.svelte';
  import NoSqlBrowser from './components/NoSqlBrowser.svelte';
  import StructurePreview from './components/StructurePreview.svelte';
  import ResultGrid from './components/ResultGrid.svelte';
  import QueryHistory from './components/QueryHistory.svelte';
  import ExcelImport from './ExcelImport.svelte';
  import ExcelExport from './ExcelExport.svelte';
  import './workbench.css';

  let { data, refreshPage, refreshing, report, sidebarOpen, toggleSidebar, username } = $props();
  let search = $state('');
  let engineFilter = $state('');
  let environmentFilter = $state('');
  const engines = $derived([...new Set(data.connections.map(row => row.engine))].sort());
  let tabs = $state([]);
  let dragId = $state(null);
  let dropId = $state(null);
  let dropAfter = $state(false);
  function dragStart(event, tab) {
    dragId = tab.id;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData('text/plain', String(tab.id));
    }
  }
  function dragOver(event, tab) {
    if (dragId === null || dragId === tab.id) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
    const rect = event.currentTarget.getBoundingClientRect();
    dropAfter = event.clientX >= rect.left + rect.width / 2;
    dropId = tab.id;
  }
  function dropTab(event, tab) {
    event.preventDefault();
    const from = dragId === null ? -1 : tabs.findIndex((item) => item.id === dragId);
    if (from < 0) {
      dragId = null;
      dropId = null;
      return;
    }
    const [moved] = tabs.splice(from, 1);
    let to = tabs.findIndex((item) => item.id === tab.id);
    if (to < 0) to = tabs.length;
    else if (dropAfter) to += 1;
    tabs.splice(to, 0, moved);
    dragId = null;
    dropId = null;
  }
  function dragEnd() {
    dragId = null;
    dropId = null;
  }
  let activeId = $state(null);
  let nextTab = 0;
  let closedTabs = $state([]);
  let renameId = $state(null);
  let renameTitle = $state('');
  let cloudTab = $state(null);
  let cloudTitle = $state('');
  let cloudBusy = $state(false);
  let cloudAsNew = $state(false);
  let excel = $state(null);

  export function openSavedScript(connectionId, script) {
    const connection = data.connections.find(row => row.id === connectionId && row.engine === script.engine);
    if (!connection) {
      report('当前目录中没有该脚本引擎可用的目标连接。',true);
      return false;
    }
    void open(connection,true,script.body,null,script.title,script.cloud);
    return true;
  }

  export function openConnection(connection) {
    void open(connection);
  }

  export function openObject(connection, schema, object) {
    open(connection);
    const tab = tabs.find(item => item.id === activeId);
    if (tab) void inspect(tab, schema, object);
  }

  export function closeAllTabs() {
    closeAllTabsInternal();
  }

  function startCloudSave(tab) {
    cloudTab = tab;
    cloudAsNew = false;
    cloudTitle = tab.cloud?.title ?? tab.title;
  }

  async function saveCloud(event) {
    event.preventDefault();
    if (cloudBusy || !cloudTab || !cloudTitle.trim()) return;
    const tab = cloudTab;
    cloudBusy = true;
    try {
      const title = cloudTitle.trim();
      const base = cloudAsNew ? null : tab.cloud;
      const saved = await api('/api/scripts',{id:base?.id,base_revision:base?.revision,
        title,engine:tab.connection.engine,body:tab.draft});
      tab.cloud = {...saved,title};
      cloudTab = null;
      report('已保存云脚本 v' + saved.revision);
    } catch (error) {
      report(error.status === 409 ? '云脚本已有新版本。原稿已保留，可另存为新脚本。' : error.message,true);
    } finally { cloudBusy = false; }
  }
  const restorable = $derived(closedTabs.find(tab => data.connections.some(row => row.id === tab.connectionId)));

  function restoreTab() {
    if (!restorable) return;
    const saved = restorable;
    closedTabs = closedTabs.filter(tab => tab !== saved);
    const connection = data.connections.find(row => row.id === saved.connectionId);
    void open(connection,true,saved.draft,saved.object,saved.title,saved.cloud);
  }

  function saveTabTitle(event, tab) {
    event.preventDefault();
    tab.title = renameTitle.trim();
    renameId = null;
  }

  function openHistory(entry) {
    const connection = data.connections.find(row => row.id === entry.connection);
    if (!connection) {
      report('当前目录中没有这条历史对应的连接。', true);
      return;
    }
    void open(connection,true,entry.sql);
  }
  const active = $derived(tabs.find(tab => tab.id === activeId));

  $effect(() => {
    clientSurface.set({
      connection: active?.connection
        ? `${active.connection.name} · ${environment(active.connection.environment)}`
        : '',
      connectionId: active?.connection?.id ?? '',
      canQuery: !!active?.capabilities?.query,
      excel: !!active?.capabilities?.excel,
    });
  });

  onMount(() => {
    void restoreSession().finally(() => { sessionReady = true; });
  });

  onMount(() => {
    const handlers = {
      'dbwong-toolbar:new-query': () => {
        if (!active?.connection) { report('请先在左侧选择一个连接。', true); return; }
        open(active.connection, true);
      },
      'dbwong-toolbar:excel-import': () => {
        if (!active?.capabilities?.excel) { report('当前连接不支持 Excel 导入。', true); return; }
        excel = {kind: 'import'};
      },
      'dbwong-toolbar:excel-export': () => {
        if (!active?.capabilities?.excel) { report('当前连接不支持 Excel 导出。', true); return; }
        if (active.object?.object) {
          excel = {kind: 'export', mode: 'table', schema: active.object.schema, table: active.object.object};
        } else if (active.resultSql && active.result && !active.result.results) {
          excel = {kind: 'export', mode: 'query', sql: active.resultSql, columns: active.result.columns, types: active.result.types};
        } else {
          report('请先选择一个表或执行一条查询。', true);
        }
      },
      'dbwong-toolbar:history': () => {
        if (!active) { report('请先在左侧选择一个连接。', true); return; }
        active.historyOpen = !active.historyOpen;
      },
    };
    for (const [type, handler] of Object.entries(handlers)) window.addEventListener(type, handler);
    return () => {
      for (const [type, handler] of Object.entries(handlers)) window.removeEventListener(type, handler);
    };
  });
  const favoriteKey = $derived('dbwong-favorites:' + username);
  let favorites = $state([]);
  $effect(() => {
    try {
      const stored = JSON.parse(localStorage.getItem(favoriteKey) ?? '[]');
      favorites = Array.isArray(stored) ? stored.filter(id => typeof id === 'string') : [];
    } catch { favorites = []; }
  });
  function toggleFavorite(id) {
    favorites = favorites.includes(id) ? favorites.filter(item => item !== id) : [...favorites,id];
    persistFavorites();
  }
  function persistFavorites() {
    try { localStorage.setItem(favoriteKey, JSON.stringify(favorites)); } catch {}
  }
  let multiSelect = $state(false);
  let selected = $state(new Set());
  function toggleSelect(id) {
    const next = new Set(selected);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selected = next;
  }
  function exitMultiSelect() {
    multiSelect = false;
    selected = new Set();
  }
  function batchFavorite(enable) {
    favorites = enable
      ? [...new Set([...favorites, ...selected])]
      : favorites.filter(id => !selected.has(id));
    persistFavorites();
  }
  function batchOpen() {
    const rows = connections.filter(row => selected.has(row.id)).slice(0, 5);
    for (const connection of rows) open(connection, true);
  }
  let sortMode = $state(loadConnectionSort(username));
  function changeSort(event) {
    sortMode = event.currentTarget.value;
    saveConnectionSort(username, sortMode);
  }
  let density = $state(loadGridDensity(username));
  function changeDensity(event) {
    density = event.currentTarget.value;
    saveGridDensity(username, density);
  }
  let tabColors = $state(loadTabColors(username));
  const tabColorOf = (connectionId) => tabColors[connectionId] ?? '';
  function setTabColor(connectionId, color) {
    const next = { ...tabColors };
    if (color) next[connectionId] = color;
    else delete next[connectionId];
    tabColors = next;
    saveTabColors(username, next);
  }
  const connections = $derived(sortConnections(
    data.connections.filter(row =>
      (!engineFilter || row.engine === engineFilter) && (!environmentFilter || row.environment === environmentFilter) &&
      [row.name, row.engine, environment(row.environment)].some(value => value.toLowerCase().includes(search.trim().toLowerCase()))
    ),
    sortMode, favorites,
  ));

  async function open(connection, force = false, draft = '', object = null, title = '', cloud = null) {
    const existing = tabs.find(tab => tab.connection.id === connection.id);
    if (existing && !force) { activeId = existing.id; return; }
    const id = ++nextTab;
    tabs.push({id, connection, draft, title, cloud, pinned:false, mode:'read', historyOpen:false, transaction:null, result:null, resultSql:null, error:'', loading:true, running:false, capabilities:null, object});
    const tab = tabs[tabs.length - 1];
    activeId = id;
    try { tab.capabilities = await api('/api/connections/capabilities', {connection:connection.id}); }
    catch (error) { report(error.message,true); }
    finally { tab.loading = false; }
    return tab;
  }

  // 刷新页面后恢复 SQL 标签（DBFlux 的会话恢复）。仅存于本浏览器标签页的 sessionStorage，不经服务端。
  const sessionKey = $derived('dbwong-session:' + username);
  function saveSession() {
    const snapshot = {
      active: tabs.findIndex(tab => tab.id === activeId),
      tabs: tabs.map(tab => ({connectionId:tab.connection.id, draft:tab.draft, title:tab.title, pinned:tab.pinned,
        cloud:$state.snapshot(tab.cloud), schema:tab.object?.schema ?? null, object:tab.object?.object ?? null})),
    };
    try { sessionStorage.setItem(sessionKey, JSON.stringify(snapshot)); } catch {}
  }
  async function restoreSession() {
    let saved = null;
    try { saved = JSON.parse(sessionStorage.getItem(sessionKey) ?? 'null'); } catch {}
    if (!Array.isArray(saved?.tabs)) return;
    const restored = [];
    for (const item of saved.tabs) {
      const connection = data.connections.find(row => row.id === item.connectionId);
      if (!connection) continue;
      const tab = await open(connection, true, item.draft ?? '', null, item.title ?? '', item.cloud ?? null);
      tab.pinned = !!item.pinned;
      if (item.schema && item.object) void inspect(tab, item.schema, item.object);
      restored.push(tab);
    }
    const target = restored[saved.active] ?? restored.at(-1);
    if (target) activeId = target.id;
  }
  // 标签变化即写入会话；恢复完成前不写，避免把空状态覆盖已保存的会话。
  $effect(() => {
    if (sessionReady) saveSession();
  });
  let sessionReady = $state(false);

  function qualifiedName(connection, schema, object) {
    const quote = connection.engine === 'mysql'
      ? value => '`' + value.replaceAll('`','``') + '`'
      : connection.engine === 'mssql'
        ? value => '[' + value.replaceAll(']',']]') + ']'
        : value => '"' + value.replaceAll('"','""') + '"';
    return quote(schema) + '.' + quote(object);
  }

  function queryObject(connection, schema, object) {
    void open(connection,true,'SELECT * FROM ' + qualifiedName(connection,schema,object) + ';');
  }

  async function copyObject(connection, schema, object) {
    try {
      await navigator.clipboard.writeText(qualifiedName(connection,schema,object));
      report('已复制限定对象名');
    } catch { report('无法写入剪贴板。',true); }
  }

  function close(id) {
    const index = tabs.findIndex(tab => tab.id === id);
    if (index < 0 || tabs[index].running || tabs[index].transaction || tabs[index].pinned) return;
    const tab = tabs[index];
    closedTabs = [{connectionId:tab.connection.id,draft:tab.draft,title:tab.title,cloud:$state.snapshot(tab.cloud),
      object:tab.object?.loading ? null : $state.snapshot(tab.object)}, ...closedTabs].slice(0,10);
    if (renameId === id) renameId = null;
    tabs.splice(index, 1);
    if (id === activeId) activeId = tabs[Math.max(0,index - 1)]?.id ?? null;
  }

  // 有关闭前未保存草稿的确认；运行中、事务中或置顶标签不可关闭。
  let closingTab = $state(null);
  function requestClose(tab) {
    if (tab.running || tab.transaction || tab.pinned) return;
    if (tab.draft.trim()) {
      closingTab = tab;
      return;
    }
    close(tab.id);
  }
  function confirmClose() {
    const tab = closingTab;
    closingTab = null;
    if (tab) close(tab.id);
  }

  let tabMenu = $state(null);
  function openTabMenu(event, tab) {
    event.preventDefault();
    tabMenu = { x: event.clientX, y: event.clientY, id: tab.id };
  }
  function closeTabMenu() { tabMenu = null; }
  function togglePin(tab) {
    tab.pinned = !tab.pinned;
    if (tab.pinned) {
      const index = tabs.indexOf(tab);
      if (index > 0) {
        tabs.splice(index, 1);
        tabs.unshift(tab);
      }
    }
    closeTabMenu();
  }
  function duplicateTab(tab) {
    open(tab.connection, true, tab.draft, tab.object ? $state.snapshot(tab.object) : null,
      tab.title, tab.cloud ? $state.snapshot(tab.cloud) : null);
    closeTabMenu();
  }
  // 分离窗口：另开一个浏览器窗口并深链接到当前连接/对象。
  function detachTab(tab) {
    const params = new URLSearchParams();
    params.set('open', tab.connection.id);
    if (tab.object) params.set('object', tab.object.schema + '.' + tab.object.object);
    window.open(window.location.origin + '/#' + params.toString(), '_blank', 'noopener');
    closeTabMenu();
  }
  function closeOtherTabs(id) {
    for (const tab of [...tabs]) if (tab.id !== id && !tab.pinned) close(tab.id);
    closeTabMenu();
  }
  function closeSideTabs(id, side) {
    const index = tabs.findIndex((tab) => tab.id === id);
    if (index < 0) return;
    for (const tab of tabs.slice(side === 'left' ? 0 : index + 1, side === 'left' ? index : tabs.length)) {
      if (!tab.pinned) close(tab.id);
    }
    closeTabMenu();
  }
  function closeAllTabsInternal() {
    for (const tab of [...tabs]) if (!tab.pinned) close(tab.id);
    closeTabMenu();
  }

  async function inspect(tab, schema, object) {
    const target = {schema, object, columns:[], indexes:[], foreignKeys:[], loading:true, error:''};
    tab.object = target;
    const current = tab.object;
    try {
      const connection = tab.connection.id;
      const [columns, indexes, foreignKeys] = await Promise.all([
        api('/api/connections/metadata', {kind:'columns',connection,schema,object}),
        api('/api/connections/metadata', {kind:'indexes',connection,schema,object}),
        api('/api/connections/metadata', {kind:'foreign_keys',connection,schema,object}).catch(() => ({rows:[]}))
      ]);
      current.columns = columns.rows;
      current.indexes = indexes.rows;
      current.foreignKeys = foreignKeys.rows;
    } catch (error) { current.error = error.message; }
    finally { current.loading = false; }
  }

  // 高风险语句先确认（DBFlux 的危险查询确认）；解释计划只读，不需要确认。
  let pendingDanger = $state(null);
  function confirmDanger() {
    const pending = pendingDanger;
    pendingDanger = null;
    if (pending) void execute(pending.tab, pending.sql, pending.explain, pending.script, true);
  }

  async function execute(tab, sql, explain = false, script = false, confirmed = false) {
    if (tab.running || !tab.capabilities?.query || !sql.trim()) return;
    if (!confirmed && !explain) {
      const reasons = dangerousReasons(sql);
      if (reasons.length) {
        pendingDanger = { tab, sql, explain, script, reasons };
        return;
      }
    }
    if (tab.transaction) {
      if (!explain && !script) await transaction(tab,'execute',sql);
      return;
    }
    tab.running = true;
    tab.cancelRequested = false;
    tab.resultSql = script ? null : sql;
    tab.runId = tab.capabilities.cancel && tab.mode === 'read' && !script ? crypto.randomUUID() : null;
    tab.result = null;
    tab.error = '';
    try { tab.result = await api('/api/connections/query', {connection:tab.connection.id,sql,mode:explain ? 'read' : tab.mode,run_id:tab.runId,explain,script,schema:tab.object?.schema}); }
    catch (error) { report(error.status === 410 ? '查询已取消。' : error.status === 412 ? '工作台已断开本次查询，SQL Server 未确认执行已停止。' : error.status === 422 ? '数据库拒绝查询或无法建立连接' : error.message, error.status !== 410); }
    finally { tab.running = false; }
  }
  async function transaction(tab, command, sql) {
    if (tab.running) return;
    const id = command === 'begin' ? crypto.randomUUID() : tab.transaction;
    tab.running = true;
    tab.error = '';
    tab.runId = null;
    if (command === 'execute') tab.result = null;
    try {
      const result = await api('/api/connections/transaction', {
        connection:tab.connection.id,tab:id,command,mode:tab.mode,sql,schema:tab.object?.schema
      });
      tab.transaction = result.active ? id : null;
      if (command === 'execute') tab.result = result;
    } catch (error) {
      if ([409,422,504].includes(error.status)) tab.transaction = null;
      tab.error = error.status === 422 ? '数据库拒绝操作，事务已结束。' : error.message;
    } finally { tab.running = false; }
  }
  async function cancel(tab) {
    if (!tab.running || !tab.runId || tab.cancelRequested) return;
    try {
      await api('/api/connections/cancel', {run_id:tab.runId});
      if (tab.running) tab.cancelRequested = true;
    } catch (error) {
      if (tab.running) tab.error = error.status === 404 ? '查询尚未就绪或已结束，可稍后重试。' : error.message;
    }
  }
</script>

<svelte:window onclick={closeTabMenu} />
<div class="workbench" class:sidebar-hidden={!sidebarOpen && !!active} class:history-visible={!!active?.historyOpen}>
  <section class="workbench-connections" aria-label="连接与对象" hidden={!sidebarOpen && !!active}>
    <div class="panel-heading"><h2>数据库连接</h2><div class="row-actions">
      <button class="secondary" onclick={() => { multiSelect = !multiSelect; selected = new Set(); }}>多选</button>
      <button class="secondary" disabled={refreshing} onclick={refreshPage}>刷新</button>
    </div></div>
    {#if multiSelect}
      <div class="row-actions connection-batch">
        <span>已选 {selected.size}/{connections.length}</span>
        <button class="secondary" type="button" onclick={() => { selected = new Set(connections.map(row => row.id)); }}>全选</button>
        <button class="secondary" type="button" onclick={() => { selected = new Set(); }}>取消全选</button>
        <button class="secondary" type="button" disabled={!selected.size} onclick={() => batchFavorite(true)}>收藏选中</button>
        <button class="secondary" type="button" disabled={!selected.size} onclick={() => batchFavorite(false)}>取消收藏</button>
        <button class="secondary" type="button" disabled={!selected.size} onclick={batchOpen}>打开选中（最多 5 个）</button>
        <button class="secondary" type="button" onclick={exitMultiSelect}>退出多选</button>
      </div>
    {/if}
    <label>查询<input bind:value={search} placeholder="搜索数据库连接"></label>
    <div class="connection-filters">
      <select aria-label="按引擎筛选连接" bind:value={engineFilter}>
        <option value="">全部引擎</option>{#each engines as engine}<option value={engine}>{engine}</option>{/each}
      </select>
      <select aria-label="按环境筛选连接" bind:value={environmentFilter}>
        <option value="">全部环境</option><option value="test">测试</option><option value="production">生产</option>
      </select>
      <select aria-label="连接排序" value={sortMode} onchange={changeSort}>
        {#each CONNECTION_SORTS as sort (sort.value)}<option value={sort.value}>{sort.label}</option>{/each}
      </select>
    </div>
    <div class="connection-tree">
    {#each connections as connection (connection.id)}
      <div class="connection-node">
        {#if multiSelect}<input type="checkbox" class="connection-check" aria-label={'选择 ' + connection.name}
          checked={selected.has(connection.id)} onchange={() => toggleSelect(connection.id)}>{/if}
        <button class="secondary connection-item" aria-pressed={active?.connection.id === connection.id}
          onclick={() => { if (multiSelect) toggleSelect(connection.id); else open(connection); }}>
          <span>{connection.name}</span><small>{connection.engine} · <span class="env-badge env-{environmentTone(connection.environment)}">{environment(connection.environment)}</span></small>
        </button>
        <button class="secondary favorite" aria-pressed={favorites.includes(connection.id)}
          aria-label={(favorites.includes(connection.id) ? '取消收藏 ' : '收藏 ') + connection.name}
          onclick={() => toggleFavorite(connection.id)}>{favorites.includes(connection.id) ? '★' : '☆'}</button>
      </div>
      {#if active?.connection.id === connection.id}
        <ObjectTree {connection} canBrowse={active.capabilities?.metadata} activeObject={active.object}
          onQuery={(schema, object) => queryObject(connection, schema, object)}
          onCopy={(schema, object) => copyObject(connection, schema, object)}
          onObject={(schema, object) => inspect(active, schema, object)} />
      {/if}
    {:else}<p>暂无可用连接</p>{/each}
    </div>
  </section>

  <section class="workbench-main" aria-label="SQL 工作区">
    <div class="workspace-command">
      <button class="secondary" aria-pressed={sidebarOpen} onclick={toggleSidebar}>连接侧栏</button>
      <button class="secondary" disabled={!restorable} onclick={restoreTab}>恢复关闭的标签</button>
      {#if active}
        <button class="secondary" onclick={() => open(active.connection,true)}>新建 SQL 标签</button>
        {#if active.capabilities?.query}
          <button class="secondary" disabled={!active.draft.trim()} onclick={() => startCloudSave(active)}>{active.cloud ? '保存云脚本版本' : '保存云脚本'}</button>
        {/if}
        <button class="secondary" disabled={active.loading || active.object?.loading} onclick={() => open(active.connection,true,active.draft,$state.snapshot(active.object))}>复制 SQL 标签</button>
        {#if active.capabilities?.excel}
          <button class="secondary" onclick={() => { excel = {kind:'import'}; }}>导入 Excel</button>
          <button class="secondary" disabled={!active.object?.object} onclick={() => {
            excel = {kind:'export', mode:'table', schema:active.object?.schema, table:active.object?.object};
          }}>导出当前表</button>
        {/if}
      {/if}
    </div>
    {#if active}
      <div class="workbench-tabs" aria-label="SQL 标签">
        {#each tabs as tab (tab.id)}
          <div class="workbench-tab tab-color-{tabColorOf(tab.connection.id)}" draggable="true"
            oncontextmenu={(event) => openTabMenu(event, tab)}
            class:dragging={dragId === tab.id}
            class:drop-before={dropId === tab.id && !dropAfter}
            class:drop-after={dropId === tab.id && dropAfter}
            ondragstart={(event) => dragStart(event, tab)}
            ondragover={(event) => dragOver(event, tab)}
            ondrop={(event) => dropTab(event, tab)}
            ondragend={dragEnd}>
            <button class="secondary" aria-pressed={tab.id === activeId} onclick={() => {activeId=tab.id}}> {tab.title || tab.connection.name}{tab.draft.trim() ? ' ' : ''}{#if tab.draft.trim()}<span class="tab-dirty" title="有未保存的草稿"></span>{/if}· {environment(tab.connection.environment)} · {tab.id}</button>
            <button class="secondary" aria-label={'重命名标签 ' + tab.id} onclick={() => { renameId=tab.id; renameTitle=tab.title; }}>✎</button>
            <button class="secondary tab-pin" aria-pressed={!!tab.pinned} title={tab.pinned ? '取消置顶' : '置顶标签'}
              aria-label={(tab.pinned ? '取消置顶 ' : '置顶 ') + tab.id} onclick={() => togglePin(tab)}>{tab.pinned ? '★' : '☆'}</button>
            <button class="secondary" disabled={tab.running || !!tab.transaction || tab.pinned} aria-label={'关闭标签 ' + tab.id} onclick={() => requestClose(tab)}>×</button>
          </div>
        {/each}
      </div>
      {#if renameId !== null}
        {@const tab = tabs.find(item => item.id === renameId)}
        {#if tab}
          <form class="tab-rename" onsubmit={(event) => saveTabTitle(event,tab)}>
            <input aria-label="SQL 标签名称" placeholder="留空使用连接名称" maxlength="80" bind:value={renameTitle}>
            <button>保存名称</button><button class="secondary" type="button" onclick={() => {renameId=null;}}>取消</button>
          </form>
        {/if}
      {/if}
      {#if tabMenu}
        {@const tab = tabs.find(item => item.id === tabMenu.id)}
        {#if tab}
          <div class="tab-menu" style="left:{tabMenu.x}px;top:{tabMenu.y}px" onclick={(event) => event.stopPropagation()}>
            <button type="button" onclick={() => { renameId = tab.id; renameTitle = tab.title; closeTabMenu(); }}>重命名标签</button>
            <div class="tab-colors"><span>标签颜色</span>
              {#each TAB_COLORS as color (color.key)}
                <button type="button" class="tab-color-dot tab-color-{color.key}" aria-label={'设为' + color.label}
                  aria-pressed={tabColorOf(tab.connection.id) === color.key}
                  onclick={() => setTabColor(tab.connection.id, color.key)}></button>
              {/each}
              <button type="button" class="secondary" disabled={!tabColorOf(tab.connection.id)}
                onclick={() => setTabColor(tab.connection.id, '')}>清除</button>
            </div>
            <button type="button" onclick={() => togglePin(tab)}>{tab.pinned ? '取消置顶' : '置顶标签'}</button>
            <button type="button" onclick={() => { closeTabMenu(); detachTab(tab); }}>在新窗口打开</button>
            <button type="button" onclick={() => duplicateTab(tab)}>复制标签</button>
            <button type="button" disabled={tab.running || !!tab.transaction || tab.pinned} onclick={() => { closeTabMenu(); requestClose(tab); }}>关闭标签</button>
            <button type="button" disabled={tabs.length < 2} onclick={() => closeOtherTabs(tab.id)}>关闭其他标签</button>
            <button type="button" disabled={tabs.findIndex(item => item.id === tab.id) === 0} onclick={() => closeSideTabs(tab.id, 'left')}>关闭左侧标签</button>
            <button type="button" disabled={tabs.findIndex(item => item.id === tab.id) === tabs.length - 1} onclick={() => closeSideTabs(tab.id, 'right')}>关闭右侧标签</button>
            <button type="button" disabled={tabs.length < 2} onclick={closeAllTabsInternal}>关闭全部标签</button>
          </div>
        {/if}
      {/if}
      {#if closingTab}
        <Modal title="放弃未保存的草稿？" close={() => { closingTab = null; }}>
          <p>标签 {closingTab.title || closingTab.id} 有未保存的 SQL，关闭后将丢弃且无法恢复。</p>
          <div class="row-actions">
            <button class="secondary" type="button" onclick={() => { closingTab = null; }}>继续编辑</button>
            <button class="destructive" type="button" onclick={confirmClose}>丢弃并关闭</button>
          </div>
        </Modal>
      {/if}
      <div class="workspace-target">{active.connection.name} · {active.connection.engine} · {environment(active.connection.environment)}{#if active.object} · {active.object.schema}.{active.object.object}{/if}</div>
      {#if active.loading}<p role="status">正在检查连接权限…</p>{/if}
      {#if active.capabilities?.query}
        <div class="row-actions">
          {#if active.capabilities.write}
            <label>执行权限<select bind:value={active.mode} disabled={active.running || !!active.transaction}>
              <option value="read">只读</option><option value="write">读写</option>
              {#if active.capabilities.ddl}<option value="ddl">读写与 DDL</option>{/if}
            </select></label>
          {/if}
          <label>行距<select aria-label="结果区行距" value={density} onchange={changeDensity}>
              {#each GRID_DENSITIES as option (option.value)}<option value={option.value}>{option.label}</option>{/each}
            </select></label>
          {#if active.capabilities.transactions}
            {#if active.transaction}
              <button class="secondary" disabled={active.running} onclick={() => transaction(active,'commit')}>提交事务</button>
              <button class="secondary" disabled={active.running} onclick={() => transaction(active,'rollback')}>回滚事务</button>
            {:else}<button class="secondary" disabled={active.running} onclick={() => transaction(active,'begin')}>开始事务</button>{/if}
          {/if}
          <button class="secondary" onclick={() => {active.historyOpen = !active.historyOpen}}>查询历史</button>
        </div>
        {#if active.transaction}<p role="status">事务进行中 · 闲置 60 秒后自动结束{active.connection.engine === 'mysql' ? ' · DDL 请在事务外执行' : ''}</p>{/if}
        {#key [active.id, active.object?.schema, active.object?.object, active.object?.columns, active.editorVersion]}
          <SqlEditor engine={active.connection.engine} draft={active.draft}
            onDraft={(value) => { active.draft = value; }} run={(sql) => execute(active,sql)} explain={active.capabilities.explain && !active.transaction ? (sql) => execute(active,sql,true) : undefined}
            script={active.capabilities.script && !active.transaction ? (sql) => execute(active,sql,false,true) : undefined}
            disabled={active.running} schema={active.object?.schema}
            objects={active.object ? { [active.object.object]: active.object.columns.map(row => row[0]) } : undefined} {report} />
        {/key}
      {:else if active.capabilities?.browser}
        {#key active.id}<NoSqlBrowser connection={active.connection} />{/key}
      {:else if active.capabilities}<p>此引擎的 SQL 工作区暂未启用。</p>{/if}
      {#if active.object}
        <details open>
          <summary>{active.object.schema}.{active.object.object}</summary>
          {#if active.object.loading}<p>正在加载结构…</p>{/if}
          {#if active.object.error}<p role="alert">{active.object.error}</p>{/if}
          <div class="table-scroll">
            <table aria-label="字段结构"><thead><tr><th>字段</th><th>类型</th><th>可空</th><th>主键</th></tr></thead>
              <tbody>{#each active.object.columns as row}<tr>{#each row as cell}<td>{cell}</td>{/each}</tr>{/each}</tbody>
            </table>
          </div>
          {#each active.object.indexes as [name, definition]}<p><strong>{name}</strong> · <code>{definition}</code></p>{/each}
          {#each active.object.foreignKeys as [name, column, refSchema, refTable, refColumn]}<p><strong>{name}</strong> · 外键 {column} → <code>{refSchema}.{refTable}({refColumn})</code></p>{/each}
          {#key [active.connection.id,active.object.schema,active.object.object]}
            {#if ['postgres','mysql','mssql'].includes(active.connection.engine)}
              <TableData connection={active.connection} object={active.object} density={density} username={username}
                onExport={(spec) => { excel = {kind:'export', mode:'table', ...spec}; }}
                onReference={(sql) => { void open(active.connection, true, sql); }} />
            {/if}
            <StructurePreview engine={active.connection.engine} object={active.object}
              onDraft={(sql) => {active.draft=sql;active.editorVersion=(active.editorVersion ?? 0)+1;}} />
          {/key}
        </details>
      {/if}
      {#if active.running}
        <div class="row-actions">
          <p role="status">{active.cancelRequested ? '已请求取消，等待数据库回执…' : '正在执行…'}</p>
          {#if active.runId}<button class="secondary" disabled={active.cancelRequested} onclick={() => cancel(active)}>取消查询</button>{/if}
        </div>
      {/if}
      {#if active.error}<p role="alert">{active.error}</p>{/if}
      <section class="workspace-results" aria-label="查询输出">
      <div class="workspace-results-heading">查询结果
        {#if active.capabilities?.excel && active.result && !active.result.results && active.result.columns?.length && active.resultSql}
          <button class="secondary" onclick={() => {
            excel = {kind:'export', mode:'query', sql:active.resultSql, columns:active.result.columns, types:active.result.types};
          }}>导出 XLSX</button>
        {/if}
      </div>
      {#key active.result}
        {#if active.result?.results}
          {#if active.result.failed_at}<p role="alert">第 {active.result.failed_at} 条语句失败（第 {active.result.failed_line} 行）。{active.result.partial_commit_possible ? 'MySQL DDL 可能已隐式提交，请核查目标库。' : '事务已回滚。'}</p>{/if}
          {#each active.result.results as item (item.statement + ":" + (item.result_set ?? 1))}
            <details open><summary>语句 {item.statement}（第 {item.line} 行）{item.result_set > 1 ? " · 结果 " + item.result_set : ""}</summary><ResultGrid result={item} {density} {username} /></details>
          {/each}
        {:else if active.result}<ResultGrid result={active.result} {density} {username} />
        {:else}<p class="workspace-empty">执行 SQL 后在此查看结果。</p>{/if}
      {/key}
      </section>
    {:else}<p class="workspace-empty">请选择一个连接打开 SQL 工作区。</p>{/if}
  </section>
  {#if active?.historyOpen}
    <section class="workspace-history" aria-label="查询历史面板">
      <div class="panel-heading"><h2>查询历史</h2><button class="secondary" onclick={() => { active.historyOpen=false; }}>关闭</button></div>
      <QueryHistory connection={active.connection.id} onSelect={openHistory} />
    </section>
  {/if}

  {#if excel?.kind === 'import' && active}
    <ExcelImport connection={active.connection} schema={active.object?.schema ?? ''} table={active.object?.object ?? ''}
      {report} onClose={() => { excel = null; }} />
  {:else if excel?.kind === 'export' && active}
    <ExcelExport connection={active.connection} mode={excel.mode} schema={excel.schema ?? ''} table={excel.table ?? ''}
      columns={excel.columns ?? []} types={excel.types ?? []} sql={excel.sql ?? ''} offset={excel.offset ?? 0}
      sort={excel.sort ?? null} descending={excel.descending ?? false} filterColumn={excel.filterColumn ?? null}
      filter={excel.filter ?? ''} {report} onClose={() => { excel = null; }} />
  {/if}
</div>

{#if pendingDanger}
  <Modal title="确认执行高风险语句？" close={() => { pendingDanger = null; }}>
    <p>以下语句可能删除数据或修改整表，执行前请确认目标库与条件。</p>
    <ul>{#each pendingDanger.reasons as reason (reason)}<li>{reason}</li>{/each}</ul>
    <pre class="cell-detail">{pendingDanger.sql}</pre>
    <div class="row-actions">
      <button class="secondary" type="button" onclick={() => { pendingDanger = null; }}>取消</button>
      <button class="destructive" type="button" onclick={confirmDanger}>仍然执行</button>
    </div>
  </Modal>
{/if}

{#if cloudTab}
  <Modal title="保存云脚本" close={() => { if (!cloudBusy) cloudTab = null; }}>
    <form onsubmit={saveCloud}>
      <label>脚本名称<input bind:value={cloudTitle} maxlength="160" required></label>
      {#if cloudTab.cloud && !cloudAsNew}<p>当前云版本 v{cloudTab.cloud.revision}</p>{/if}
      <div class="row-actions">
        {#if cloudTab.cloud && !cloudAsNew}<button class="secondary" type="button" disabled={cloudBusy} onclick={() => {
          cloudAsNew = true;
        }}>改为另存新脚本</button>{/if}
        <button disabled={cloudBusy}>保存</button>
      </div>
    </form>
  </Modal>
{/if}
