<script>
  import Modal from '../../shared/components/Modal.svelte';
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows as rows } from '../../shared/display.js';
  let query = $state('');
  import { environment, status } from '../../shared/display.js';
  import { api } from '../../shared/api.js';
  let { data, detailId, open, refreshPage, refreshing, report } = $props();
  let busy = $state(false);
  let batchOpen = $state(false);
  let batchRunning = $state(false);
  let batchRows = $state([]);
  const probeLabels = {'probe.ok':'连接成功','probe.failed':'连接或认证失败','probe.timeout':'连接测试超时'};
  const filtered = $derived(rows(connectionRows, query));
  function prepareBatch() {
    batchRows = filtered.filter(row => row.enabled).map(({id,name}) => ({id,name,state:'等待测试',request:null}));
    batchOpen = true;
  }
  async function testBatch() {
    if (batchRunning) return;
    batchRunning = true;
    try {
      for (const row of batchRows) {
        row.state = '测试中';
        try {
          const result = await api('/api/admin/probe', {connection:row.id});
          row.state = probeLabels[result.outcome] ?? '未知结果';
          row.request = result.request;
        } catch (error) { row.state = error.message; }
      }
    } finally { batchRunning = false; }
  }
  const connectionRows = $derived((data?.connections ?? []).map(row => ({
    ...row, cells: [row.name, row.engine, environment(row.environment), status(row.enabled)]
  })));
  const selected = $derived(connectionRows.find(row => row.id === detailId));
  async function probe(row) {
    busy = true;
    try {
      const result = await api('/api/admin/probe', {connection:row.id});
      report(({'probe.ok':'已连接，查询成功','probe.failed':'连接或认证失败','probe.timeout':'连接测试超时'})[result.outcome], result.outcome !== 'probe.ok');
    } catch (error) { report(error.message, true); }
    finally { busy = false; }
  }
</script>

{#if detailId}
  {#if selected}
    <ResourceList title="连接详情" bind:query
      rows={rows([{cells:['名称',selected.name]},{cells:['编号',selected.id]},{cells:['引擎',selected.engine]},
        {cells:['环境',environment(selected.environment)]},{cells:['状态',status(selected.enabled)]},
        {cells:['描述',selected.description || '—']}], query)}
      columns={['字段','内容']} refresh={refreshPage} {refreshing} toolbar={detailActions} />
  {:else}<section class="detail">此连接不存在或已删除。 <a class="secondary" href="/admin#connections">返回列表</a></section>{/if}
{:else}
  <ResourceList refresh={refreshPage} {refreshing} title="连接管理" bind:query
    rows={filtered} toolbar={listTools} columns={['名称','引擎','环境','状态']}
    actions={connectionActions} create={() => open('connection')} />
{/if}
{#snippet connectionActions(row)}
  <a class="secondary" href={'/admin/connections/' + row.id}>详情</a>
  <button class="secondary" onclick={() => open('edit_connection', row)}>编辑</button>
  <button class="secondary destructive" onclick={() => open('delete_connection', row)}>删除</button>
{/snippet}
{#snippet detailActions()}
  <a class="secondary" href="/admin#connections">返回列表</a>
    <button class="secondary" onclick={() => open('edit_connection', selected)}>编辑</button>
    <button class="secondary" disabled={!selected.enabled || busy} onclick={() => probe(selected)}>测试连接</button>
{/snippet}

{#snippet listTools()}
  <button class="secondary" disabled={!filtered.some(row => row.enabled)} onclick={prepareBatch}>批量测试</button>
{/snippet}

{#if batchOpen}
  <Modal title="批量测试连接" wide close={() => { if (!batchRunning) batchOpen=false; }}>
    <div class="table-scroll">
      <table aria-label="连接测试结果"><thead><tr><th>连接</th><th>测试结果</th><th>请求编号</th></tr></thead>
      <tbody>{#each batchRows as row (row.id)}<tr><td>{row.name}</td><td aria-live="polite">{row.state}</td><td>{row.request ?? '—'}</td></tr>{/each}</tbody>
      </table>
    </div>
    <div class="row-actions"><button disabled={batchRunning} onclick={testBatch}>开始测试</button></div>
  </Modal>
{/if}
