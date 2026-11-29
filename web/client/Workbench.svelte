<script>
  import { environment } from '../shared/display.js';
  import { api } from '../shared/api.js';
  import ObjectTree from './components/ObjectTree.svelte';
  import SqlEditor from './components/SqlEditor.svelte';
  import TableData from './components/TableData.svelte';
  import NoSqlBrowser from './components/NoSqlBrowser.svelte';
  import StructurePreview from './components/StructurePreview.svelte';
  import ResultGrid from './components/ResultGrid.svelte';
  import QueryHistory from './components/QueryHistory.svelte';
  import './workbench.css';

  let { data, refreshPage, refreshing, report } = $props();
  let search = $state('');
  let tabs = $state([]);
  let activeId = $state(null);
  let nextTab = 0;
  const active = $derived(tabs.find(tab => tab.id === activeId));
  const connections = $derived(data.connections.filter(row =>
    [row.name, row.engine, environment(row.environment)].some(value => value.toLowerCase().includes(search.trim().toLowerCase()))
  ));

  async function open(connection, force = false) {
    const existing = tabs.find(tab => tab.connection.id === connection.id);
    if (existing && !force) { activeId = existing.id; return; }
    const id = ++nextTab;
    tabs.push({id, connection, draft:'', mode:'read', historyOpen:false, transaction:null, result:null, error:'', loading:true, running:false, capabilities:null, object:null});
    const tab = tabs[tabs.length - 1];
    activeId = id;
    try { tab.capabilities = await api('/api/connections/capabilities', {connection:connection.id}); }
    catch (error) { report(error.message,true); }
    finally { tab.loading = false; }
  }

  function close(id) {
    const index = tabs.findIndex(tab => tab.id === id);
    if (index < 0 || tabs[index].running || tabs[index].transaction) return;
    tabs.splice(index, 1);
    if (id === activeId) activeId = tabs[Math.max(0,index - 1)]?.id ?? null;
  }

  async function inspect(tab, schema, object) {
    const target = {schema, object, columns:[], indexes:[], loading:true, error:''};
    tab.object = target;
    const current = tab.object;
    try {
      const connection = tab.connection.id;
      const [columns, indexes] = await Promise.all([
        api('/api/connections/metadata', {kind:'columns',connection,schema,object}),
        api('/api/connections/metadata', {kind:'indexes',connection,schema,object})
      ]);
      current.columns = columns.rows;
      current.indexes = indexes.rows;
    } catch (error) { current.error = error.message; }
    finally { current.loading = false; }
  }

  async function execute(tab, sql, explain = false, script = false) {
    if (tab.running || !tab.capabilities?.query || !sql.trim()) return;
    if (tab.transaction) {
      if (!explain && !script) await transaction(tab,'execute',sql);
      return;
    }
    tab.running = true;
    tab.cancelRequested = false;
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

<div class="workbench">
  <section class="workbench-connections" aria-label="连接与对象">
    <div class="panel-heading"><h2>数据库连接</h2><button class="secondary" disabled={refreshing} onclick={refreshPage}>刷新</button></div>
    <label>查询<input bind:value={search} placeholder="搜索数据库连接"></label>
    {#each connections as connection (connection.id)}
      <button class="secondary connection-item" aria-pressed={active?.connection.id === connection.id} onclick={() => open(connection)}>
        <span>{connection.name}</span><small>{connection.engine} · {environment(connection.environment)}</small>
      </button>
    {:else}<p>暂无可用连接</p>{/each}
    {#if active}
      {#key active.connection.id}
        <ObjectTree connection={active.connection} canBrowse={active.capabilities?.metadata}
          onObject={(schema, object) => inspect(active, schema, object)} />
      {/key}
    {/if}
  </section>

  <section class="workbench-main" aria-label="SQL 工作区">
    {#if active}
      <div class="workbench-tabs" aria-label="SQL 标签">
        {#each tabs as tab (tab.id)}
          <div class="workbench-tab">
            <button class="secondary" aria-pressed={tab.id === activeId} onclick={() => {activeId=tab.id}}>{tab.connection.name} · {environment(tab.connection.environment)} · {tab.id}</button>
            <button class="secondary" disabled={tab.running || !!tab.transaction} aria-label={'关闭标签 ' + tab.id} onclick={() => close(tab.id)}>×</button>
          </div>
        {/each}
        <button class="secondary" onclick={() => open(active.connection,true)}>新建 SQL 标签</button>
      </div>
      <h2>{active.connection.name} · {environment(active.connection.environment)}</h2>
      {#if active.loading}<p role="status">正在检查连接权限…</p>{/if}
      {#if active.capabilities?.query}
        <div class="row-actions">
          {#if active.capabilities.write}
            <label>执行权限<select bind:value={active.mode} disabled={active.running || !!active.transaction}>
              <option value="read">只读</option><option value="write">读写</option>
              {#if active.capabilities.ddl}<option value="ddl">读写与 DDL</option>{/if}
            </select></label>
          {/if}
          {#if active.capabilities.transactions}
            {#if active.transaction}
              <button class="secondary" disabled={active.running} onclick={() => transaction(active,'commit')}>提交事务</button>
              <button class="secondary" disabled={active.running} onclick={() => transaction(active,'rollback')}>回滚事务</button>
            {:else}<button class="secondary" disabled={active.running} onclick={() => transaction(active,'begin')}>开始事务</button>{/if}
          {/if}
          <button class="secondary" onclick={() => {active.historyOpen = !active.historyOpen}}>查询历史</button>
        </div>
        {#if active.transaction}<p role="status">事务进行中 · 闲置 60 秒后自动结束{active.connection.engine === 'mysql' ? ' · DDL 请在事务外执行' : ''}</p>{/if}
        {#if active.historyOpen}
          <QueryHistory onSelect={(sql) => {active.draft=sql; active.historyOpen=false; active.editorVersion=(active.editorVersion ?? 0)+1;}} />
        {/if}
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
          {#key [active.connection.id,active.object.schema,active.object.object]}
            {#if ['postgres','mysql','mssql'].includes(active.connection.engine)}
              <TableData connection={active.connection} object={active.object} />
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
      {#key active.result}
        {#if active.result?.results}
          {#if active.result.failed_at}<p role="alert">第 {active.result.failed_at} 条语句失败（第 {active.result.failed_line} 行）。{active.result.partial_commit_possible ? 'MySQL DDL 可能已隐式提交，请核查目标库。' : '事务已回滚。'}</p>{/if}
          {#each active.result.results as item (item.statement + ":" + (item.result_set ?? 1))}
            <details open><summary>语句 {item.statement}（第 {item.line} 行）{item.result_set > 1 ? " · 结果 " + item.result_set : ""}</summary><ResultGrid result={item} /></details>
          {/each}
        {:else}<ResultGrid result={active.result} />{/if}
      {/key}
    {:else}<p>请选择一个连接打开 SQL 工作区。</p>{/if}
  </section>
</div>
