<script>
  import { onMount } from 'svelte';
  import ResourceList from '../shared/components/ResourceList.svelte';
  import { filterRows } from '../shared/display.js';
  import { api } from '../shared/api.js';
  let { report } = $props();
  let entries = $state([]);
  let cursor = $state(null);
  let query = $state('');
  let busy = $state(false);
  let id = $state(null);
  let revision = $state(0);
  let title = $state('');
  let engine = $state('postgres');
  let body = $state('');
  let savedBody = $state('');
  let savedTitle = $state('');
  let editing = $state(false);
  async function load(append = false) {
    const data = await api('/api/scripts' + (append ? '?before=' + cursor : ''));
    entries = append ? [...entries, ...data.entries] : data.entries;
    cursor = data.next_before;
  }
  async function run(task) {
    if (busy) return;
    busy = true;
    try { await task(); }
    catch (error) { report(error.message,true); }
    finally { busy = false; }
  }
  function fresh() {
    id = null; revision = 0; title = ''; body = ''; engine = 'postgres'; editing = true;
  }
  async function open(row) {
    const data = await api('/api/scripts/' + row.id + '/revisions/' + row.revision);
    id = row.id; revision = row.revision; title = savedTitle = data.title;
    engine = data.engine; body = savedBody = data.body; editing = true;
  }
  async function save(event) {
    event.preventDefault();
    await run(async () => {
      const result = await api('/api/scripts',{id,base_revision:id ? revision : undefined,title,engine,body});
      id = result.id; revision = result.revision; savedTitle = title; savedBody = body;
      report('脚本已保存');
    });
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
        <button type="button" class="secondary" disabled={!id || busy || title !== savedTitle || body !== savedBody} onclick={submit}>提交审核</button>
        <button disabled={busy}>保存版本</button>
      </div></div>
      <label>脚本名称<input bind:value={title} required maxlength="160"></label>
      <label>引擎<select bind:value={engine} disabled={!!id}><option value="postgres">PostgreSQL</option><option value="mysql">MySQL</option><option value="mssql">SQL Server</option></select></label>
      <label>SQL<textarea bind:value={body} required rows="14" maxlength="65536"></textarea></label>
    </form>
  </section>
{:else}
  <ResourceList title="我的脚本" bind:query refresh={() => run(load)} refreshing={busy} create={fresh}
    rows={filterRows(entries.map(row => ({...row,cells:[row.title,row.engine,row.revision]})),query)}
    columns={['名称','引擎','版本']} actions={actions} more={more} />
{/if}

{#snippet actions(row)}<button class="secondary" disabled={busy} onclick={() => run(() => open(row))}>编辑</button>{/snippet}
{#snippet more()}{#if cursor}<button class="secondary" disabled={busy} onclick={() => run(() => load(true))}>加载更多</button>{/if}{/snippet}
