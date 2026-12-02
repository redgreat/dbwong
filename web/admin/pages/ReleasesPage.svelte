<script>
  import { onMount } from 'svelte';
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows } from '../../shared/display.js';
  import { api } from '../../shared/api.js';
  let { report, admin = false } = $props();
  let query = $state('');
  let entries = $state([]);
  let cursor = $state(null);
  let busy = $state(false);
  let selected = $state(null);
  let note = $state('');
  const statuses = {pending:'待审核', approved:'已通过', rejected:'已驳回', released:'已执行'};
  let targets = $state([]);
  let targetId = $state('');
  let running = $state(false);

  async function load(append = false) {
    if (busy) return;
    busy = true;
    try {
      const data = await api('/api/releases' + (append ? '?before=' + cursor : ''));
      entries = append ? [...entries, ...data.entries] : data.entries;
      cursor = data.next_before;
    } catch (error) { report(error.message,true); }
    finally { busy = false; }
  }
  async function detail(row) {
    busy = true;
    try {
      selected = {...row, ...(await api('/api/releases/' + row.id))};
      note = '';
      targets = [];
      targetId = '';
      if (admin && selected.status === 'approved') {
        const overview = await api('/api/admin');
        targets = (overview.connections ?? []).filter(
          connection => connection.environment === 'production' && connection.engine === selected.engine,
        );
      }
    }
    catch (error) { report(error.message,true); }
    finally { busy = false; }
  }
  async function execute() {
    if (running || !targetId) return;
    running = true;
    try {
      const result = await api('/api/admin/releases/' + selected.id + '/execute', {connection: targetId});
      report(`已执行到生产：${result.status === 'ok' ? '成功' : '失败'}，影响 ${result.affected} 行`);
      selected = null;
      targetId = '';
      await load();
    } catch (error) { report(error.message,true); }
    finally { running = false; }
  }
  async function requestAi() {
    if (busy) return;
    busy = true;
    try {
      const result = await api('/api/releases/' + selected.id + '/ai', {});
      if (selected) {
        selected.ai_note = result.ai_note;
        entries = entries.map(row => row.id === selected.id ? {...row,has_ai_note:true} : row);
      }
      report('AI 审核建议已保存');
    } catch (error) { report(error.message,true); }
    finally { busy = false; }
  }
  async function decide(approved) {
    if (busy || !note.trim()) return;
    busy = true;
    try {
      await api('/api/releases/' + selected.id, {approved, note});
      selected = null;
      report('审核意见已保存');
    } catch (error) { report(error.message,true); }
    finally { busy = false; }
    if (!selected) await load();
  }
  onMount(() => { void load(); });
</script>

{#if selected}
  <section>
    <div class="panel-heading">
      <h2>{selected.title} · v{selected.revision}</h2>
      <div class="row-actions">
        <button class="secondary" onclick={() => { selected = null; }}>返回列表</button>
        {#if admin && selected.status === 'pending'}
          {#if selected.ai_available && !selected.ai_note}<button class="secondary" disabled={busy} onclick={requestAi}>运行 AI 审核</button>{/if}
          <button class="secondary" disabled={!note.trim() || busy} onclick={() => decide(false)}>驳回</button>
          <button disabled={!note.trim() || busy} onclick={() => decide(true)}>通过</button>
        {/if}
      </div>
    </div>
    <p>{selected.id} · {selected.actor} · {statuses[selected.status]}</p>
    {#if selected.note}<p>人工审核意见：{selected.note}</p>{/if}
    {#if selected.ai_note}
      <h2>AI 审核建议</h2><pre class="script-body">{selected.ai_note}</pre>
    {:else}<p>AI 审核：{selected.ai_available ? '暂无建议' : '服务未配置'}</p>{/if}
    {#if admin && selected.status === 'pending'}<label>人工审核意见<textarea bind:value={note} maxlength="2000" rows="3"></textarea></label>{/if}
    {#if admin && selected.status === 'approved'}
      <h2>执行到生产</h2>
      {#if targets.length}
        <div class="row-actions">
          <label>生产连接
            <select bind:value={targetId}>
              <option value="">选择生产连接</option>
              {#each targets as connection (connection.id)}<option value={connection.id}>{connection.name}</option>{/each}
            </select>
          </label>
          <button disabled={running || !targetId} onclick={execute}>执行该版本</button>
        </div>
      {:else}<p>没有引擎匹配的生产连接可用于执行。</p>{/if}
    {/if}
    <pre class="script-body">{selected.body}</pre>
  </section>
{:else}
  <ResourceList title="发布审核" bind:query refresh={() => load()} refreshing={busy}
    rows={filterRows(entries.map(row => ({...row,cells:[row.id,row.title,row.revision,row.actor,row.has_ai_note ? '已生成' : '暂无',statuses[row.status]]})),query)}
    columns={['单据编号','脚本','版本','提交人','AI 审核','人工审核']} actions={actions} more={more} />
{/if}

{#snippet actions(row)}<button class="secondary" disabled={busy} onclick={() => detail(row)}>详情</button>{/snippet}
{#snippet more()}{#if cursor}<button class="secondary" disabled={busy} onclick={() => load(true)}>加载更多</button>{/if}{/snippet}
