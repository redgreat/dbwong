<script>
  import { onMount } from 'svelte';
  import ResourceList from '../shared/components/ResourceList.svelte';
  import { api } from '../shared/api.js';
  import { downloadSql } from './sqlFile.js';
  let { report, connections, onOpen } = $props();
  let entries = $state([]);
  let cursor = $state(null);
  let query = $state('');
  let filterEngine = $state('');
  let activeFilters = $state('');
  let busy = $state(false);
  let id = $state(null);
  let revision = $state(0);
  let title = $state('');
  let engine = $state('postgres');
  let body = $state('');
  let savedBody = $state('');
  let savedTitle = $state('');
  let editing = $state(false);
  let versionNumber = $state(1);
  let versions = $state(null);
  let versionCursor = $state(null);
  const versionDate = new Intl.DateTimeFormat('zh-CN', {dateStyle:'medium', timeStyle:'short'});
  let preview = $state(null);
  let conflict = $state(null);
  const comparison = $derived(conflict ?? preview);
  const changed = $derived.by(() => {
    if (!comparison) return null;
    const previous = comparison.body.split(/\r?\n/);
    const current = body.split(/\r?\n/);
    let start = 0;
    while (start < previous.length && start < current.length && previous[start] === current[start]) start++;
    let endPrevious = previous.length;
    let endCurrent = current.length;
    while (endPrevious > start && endCurrent > start && previous[endPrevious-1] === current[endCurrent-1]) {
      endPrevious--;
      endCurrent--;
    }
    return {line:start+1,previous:previous.slice(start,endPrevious).join('\n'),
      current:current.slice(start,endCurrent).join('\n'),same:start===previous.length && start===current.length};
  });
  let target = $state('');
  const targets = $derived(connections.filter(row => row.engine === engine));
  function sendToWorkbench(fromPreview = false) {
    if (!target || (fromPreview && !preview)) return;
    const selected = fromPreview ? preview : {title,body};
    const cloud = !fromPreview && id ? {id,revision,title} : null;
    onOpen(target,{...selected,engine,cloud});
  }
  async function loadVersion(event) {
    event.preventDefault();
    if (!id || !Number.isInteger(versionNumber) || versionNumber < 1 || versionNumber > revision) return;
    await run(() => compareVersion(versionNumber));
  }
  async function compareVersion(number) {
    preview = await api('/api/scripts/' + id + '/revisions/' + number);
  }
  async function loadVersions(append = false) {
    const data = await api('/api/scripts/' + id + '/revisions' + (append ? '?before=' + versionCursor : ''));
    versions = append ? [...versions, ...data.entries] : data.entries;
    versionCursor = data.next_before;
  }
  function restorePreview() {
    body = preview.body;
    title = preview.title;
    preview = null;
  }
  async function load(append = false) {
    const params = new URLSearchParams(append ? activeFilters : '');
    if (append) params.set('before', cursor);
    else {
      if (query) params.set('q', query);
      if (filterEngine) params.set('engine', filterEngine);
    }
    const data = await api('/api/scripts' + (params.size ? '?' + params : ''));
    entries = append ? [...entries, ...data.entries] : data.entries;
    cursor = data.next_before;
    if (!append) activeFilters = params.toString();
  }
  async function run(task) {
    if (busy) return;
    busy = true;
    try { await task(); }
    catch (error) { report(error.message,true); }
    finally { busy = false; }
  }
  function fresh() {
    if (busy) return;
    startDraft('', '', 'postgres');
  }
  function startDraft(initialTitle, initialBody, initialEngine) {
    versions = null;
    id = null; preview = null; conflict = null; target = ''; revision = 0;
    savedTitle = savedBody = '';
    title = initialTitle; body = initialBody; engine = initialEngine; editing = true;
  }
  async function importSql(event) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    await run(async () => {
      if (!file.name.toLowerCase().endsWith('.sql')) throw new Error('请选择 .sql 文件。');
      if (file.size > 1_048_576) throw new Error('SQL 文件不能超过 1 MiB。');
      let content;
      try { content = new TextDecoder('utf-8', {fatal:true}).decode(await file.arrayBuffer()); }
      catch { throw new Error('无法读取 SQL 文件，请使用 UTF-8 编码。'); }
      if (!content.trim() || content.includes(String.fromCharCode(0))) throw new Error('SQL 文件为空或包含无效字符。');
      const name = [...file.name.slice(0, -4).trim()].slice(0, 160).join('') || '导入脚本';
      startDraft(name, content, filterEngine || 'postgres');
    });
  }
  function exportSql(document, suffix) {
    const name = [...document.title.trim().replace(/[<>:"/\\|?*]/g, '_').replace(/[. ]+$/g, '')].slice(0, 100).join('') || '脚本';
    downloadSql(document.body, name + suffix + '.sql');
  }
  async function open(row) {
    const data = await api('/api/scripts/' + row.id + '/revisions/' + row.revision);
    preview = null; conflict = null; target = ''; versionNumber = Math.max(1,row.revision-1);
    versions = null;
    id = row.id; revision = row.revision; title = savedTitle = data.title;
    engine = data.engine; body = savedBody = data.body; editing = true;
  }
  async function persist(asCopy = false) {
    if (new Blob([body]).size > 1_048_576) throw new Error('SQL 正文不能超过 1 MiB。');
    const saved = {title,engine,body};
    if (asCopy) saved.title = [...title.trim()].slice(0,155).join('') + '（副本）';
    try {
      const result = await api('/api/scripts',{...saved,id:asCopy ? undefined : id,
        base_revision:!asCopy && id ? revision : undefined});
      id = result.id; revision = result.revision; title = savedTitle = saved.title; savedBody = saved.body;
      versions = null;
      preview = null; conflict = null; versionNumber = Math.max(1,revision-1);
      report(asCopy ? '已保存为新脚本' : '脚本已保存');
    } catch (error) {
      if (error.status !== 409 || asCopy || !id) throw error;
      conflict = await api('/api/scripts/' + id + '/latest');
      report('云端已有新版本。请核对差异后重试，或保存为副本。',true);
    }
  }
  async function save(event) {
    event.preventDefault();
    await run(() => persist());
  }
  function adoptBase() {
    revision = conflict.revision;
    savedTitle = conflict.title;
    savedBody = conflict.body;
    versionNumber = Math.max(1,revision-1);
    conflict = null;
  }
  async function submit() {
    await run(async () => {
      const result = await api('/api/releases',{script:id,revision});
      report('已提交发布审核 · ' + result.id);
    });
  }
  onMount(() => { void run(load); });
</script>

{#if editing}
  <section>
    <form onsubmit={save}>
      <div class="panel-heading"><h2>{id ? '脚本 v' + revision : '新增脚本'}</h2><div class="row-actions">
        <button type="button" class="secondary" disabled={busy} onclick={() => {editing=false; void run(load);}}>返回列表</button>
        <button type="button" class="secondary" disabled={busy || !body.trim()} onclick={() => exportSql({title,body}, ' · 草稿')}>下载草稿</button>
        <button type="button" class="secondary" disabled={!id || busy || title !== savedTitle || body !== savedBody} onclick={submit}>提交审核</button>
        {#if id}<button class="secondary" type="button" disabled={busy || !title.trim() || !body.trim()} onclick={() => run(() => persist(true))}>另存为副本</button>{/if}
        <button disabled={busy || !!conflict}>保存版本</button>
      </div></div>
      <label>脚本名称<input bind:value={title} readonly={busy} required maxlength="160"></label>
      <label>引擎<select bind:value={engine} disabled={busy || !!id}><option value="postgres">PostgreSQL</option><option value="mysql">MySQL</option><option value="mssql">SQL Server</option></select></label>
      <label>SQL<textarea bind:value={body} readonly={busy} required rows="14" maxlength="1048576"></textarea></label>
    </form>
    {#if id}
      <form class="script-version-tools" onsubmit={loadVersion}>
        <label>查看版本<input type="number" min="1" max={revision} required bind:value={versionNumber}></label>
        <button class="secondary" disabled={busy}>查看版本</button>
        <button type="button" class="secondary" disabled={busy} onclick={() => versions ? versions = null : run(loadVersions)}>{versions ? '收起版本目录' : '版本目录'}</button>
      </form>
      {#if versions}
        <section aria-label="版本目录" class="script-catalog">
          <ul>
            {#each versions as version (version.revision)}
              <li><span>v{version.revision} · {version.title}</span><time datetime={new Date(version.created_at * 1000).toISOString()}>{versionDate.format(version.created_at * 1000)}</time>
                <button type="button" class="secondary" disabled={busy} onclick={() => run(() => compareVersion(version.revision))}>对照版本</button>
              </li>
            {/each}
          </ul>
          {#if versionCursor}<button type="button" class="secondary" disabled={busy} onclick={() => run(() => loadVersions(true))}>加载更早版本</button>{/if}
        </section>
      {/if}
    {/if}
    {#if comparison}
      <div class="panel-heading"><h3>{conflict ? '最新云版本' : '历史版本'} v{comparison.revision}</h3>
        {#if conflict}
          <button class="secondary" disabled={busy} onclick={adoptBase}>保留当前稿并更新保存基准</button>
        {:else}<div class="row-actions">
          <button class="secondary" disabled={busy} onclick={() => exportSql(preview, ' · v' + preview.revision)}>下载历史版本</button>
          <button class="secondary" disabled={busy} onclick={restorePreview}>恢复到编辑草稿</button>
        </div>{/if}
      </div>
      <div class="script-compare">
        <label>{conflict ? '云端 SQL' : '历史 SQL'}<textarea readonly rows="10" value={comparison.body}></textarea></label>
        <label>当前编辑稿<textarea readonly rows="10" value={body}></textarea></label>
      </div>
      {#if changed}
        {#if changed.same}<p>SQL 正文一致</p>
        {:else}
          <details open><summary>差异范围 · 从第 {changed.line} 行开始</summary>
            <div class="script-compare">
              <label>对照版本的差异<textarea readonly rows="5" value={changed.previous}></textarea></label>
              <label>当前稿的差异<textarea readonly rows="5" value={changed.current}></textarea></label>
            </div>
          </details>
        {/if}
      {/if}
    {/if}
    <div class="script-version-tools">
      <label>工作台目标<select bind:value={target}><option value="">选择同引擎连接</option>
        {#each targets as row (row.id)}<option value={row.id}>{row.name} · {row.environment === 'production' ? '生产' : '测试'}</option>{/each}
      </select></label>
      <button class="secondary" disabled={busy || !target || !body.trim()} onclick={() => sendToWorkbench()}>在工作台打开</button>
      {#if preview}<button class="secondary" disabled={busy || !target} onclick={() => sendToWorkbench(true)}>在工作台打开历史版本</button>{/if}
    </div>
  </section>
{:else}
  <ResourceList title="我的脚本" bind:query onSearch={() => run(load)} refresh={() => run(load)} refreshing={busy} create={fresh}
    rows={entries.map(row => ({...row,cells:[row.title,row.engine,row.revision]}))}
    columns={['名称','引擎','版本']} actions={actions} more={more} toolbar={engineFilter} />
{/if}

{#snippet actions(row)}<button class="secondary" disabled={busy} onclick={() => run(() => open(row))}>编辑</button>{/snippet}
{#snippet more()}{#if cursor}<button class="secondary" disabled={busy} onclick={() => run(() => load(true))}>加载更多</button>{/if}{/snippet}
{#snippet engineFilter()}
  <label class="script-engine-filter">引擎<select aria-label="筛选引擎" value={filterEngine} disabled={busy} onchange={event => { filterEngine = event.currentTarget.value; void run(load); }}>
    <option value="">全部</option><option value="postgres">PostgreSQL</option><option value="mysql">MySQL</option><option value="mssql">SQL Server</option>
  </select></label>
  <label class="secondary sql-file">导入 SQL 文件<input type="file" accept=".sql" disabled={busy} onchange={importSql}></label>
{/snippet}

<style>
  .script-compare { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,260px),1fr)); gap:12px; }
  .script-version-tools { display:flex; align-items:end; flex-wrap:wrap; gap:8px; margin:12px 0; }
  .script-catalog ul { list-style:none; padding:0; margin:0; }
  .script-catalog li { display:flex; flex-wrap:wrap; align-items:center; gap:8px 16px; padding:6px 0; }
  .script-catalog li span { flex:1 1 180px; overflow-wrap:anywhere; }
  .script-engine-filter { margin:0; }
</style>
