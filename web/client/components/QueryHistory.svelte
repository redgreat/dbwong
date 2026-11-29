<script>
  import { onMount } from 'svelte';
  import { api } from '../../shared/api.js';

  let { onSelect } = $props();
  let entries = $state([]);
  let cursor = $state(null);
  let loading = $state(false);
  let error = $state('');
  const labels = {cancelled:'已取消',pending:'待核查',ok:'成功',failed:'失败',timeout:'超时',denied:'已拒绝'};

  async function load(append = false) {
    if (loading) return;
    loading = true;
    error = '';
    try {
      const page = await api('/api/connections/history' + (append ? '?before=' + encodeURIComponent(cursor) : ''));
      entries = append ? [...entries, ...page.entries] : page.entries;
      cursor = page.next_before;
    } catch (failure) { error = failure.message; }
    finally { loading = false; }
  }

  onMount(() => { void load(); });
</script>

<section aria-label="个人查询历史">
  <div class="panel-heading"><h2>个人查询历史</h2><button class="secondary" disabled={loading} onclick={() => load()}>刷新</button></div>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if !entries.length && !loading && !error}<p>暂无记录</p>{/if}
  <div class="table-scroll">
    <table aria-label="历史查询"><thead><tr><th>时间</th><th>连接</th><th>结果</th><th>SQL</th><th>操作</th></tr></thead>
      <tbody>{#each entries as entry (entry.id)}
        <tr><td>{new Date(entry.created_at).toLocaleString()}</td><td>{entry.name ?? entry.connection}</td>
          <td>{labels[entry.status] ?? entry.status}</td><td class="history-sql">{entry.sql}</td>
          <td><button class="secondary" onclick={() => onSelect(entry.sql)}>回填草稿</button></td></tr>
      {/each}</tbody>
    </table>
  </div>
  {#if cursor}<button class="secondary" disabled={loading} onclick={() => load(true)}>加载更多</button>{/if}
</section>
