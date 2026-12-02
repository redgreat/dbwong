<script>
  import { onMount } from 'svelte';
  import { api } from '../../shared/api.js';

  let { onSelect, connection } = $props();
  let entries = $state([]);
  let cursor = $state(null);
  let loading = $state(false);
  let error = $state('');
  let search = $state('');
  let status = $state('');
  let mode = $state('');
  let currentOnly = $state(false);
  let copiedId = $state(null);
  const visible = $derived(entries.filter(entry =>
    (!currentOnly || entry.connection === connection) && (!status || entry.status === status) &&
    (!mode || entry.mode === mode) &&
    [entry.sql,entry.name ?? entry.connection].some(value => String(value).toLowerCase().includes(search.trim().toLowerCase()))
  ));
  const labels = {cancelled:'已取消',pending:'待核查',ok:'成功',failed:'失败',timeout:'超时',denied:'已拒绝',cancel_unconfirmed:'取消待确认'};
  const modeLabels = {read:'只读', write:'读写', ddl:'DDL'};
  const modeLabel = (mode) => modeLabels[mode] ?? mode;

  const escapeHtml = (value) => String(value).replace(/[&<>"']/g, (ch) => (
    {'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[ch]
  ));

  async function copySql(entry) {
    try {
      await navigator.clipboard.writeText(entry.sql);
      copiedId = entry.id;
    } catch {
      copiedId = null;
    }
  }

  // 仅用于当前已加载记录的关键字高亮，文本先转义再插入 mark。
  function highlight(text, term) {
    const safe = escapeHtml(text);
    const needle = term.trim();
    if (!needle) return safe;
    const pattern = escapeHtml(needle).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return safe.replace(new RegExp(pattern, 'gi'), (match) => `<mark>${match}</mark>`);
  }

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
  <div class="query-history-filters">
    <input aria-label="搜索已加载历史" placeholder="搜索已加载历史" bind:value={search}>
    <select aria-label="按状态筛选历史" bind:value={status}>
      <option value="">全部状态</option>{#each Object.entries(labels) as [key,label]}<option value={key}>{label}</option>{/each}
    </select>
    <select aria-label="按模式筛选历史" bind:value={mode}>
      <option value="">全部模式</option>{#each Object.entries(modeLabels) as [key,label]}<option value={key}>{label}</option>{/each}
    </select>
    {#if connection}<label class="history-toggle"><input type="checkbox" bind:checked={currentOnly}>仅当前连接</label>{/if}
  </div>
  {#if entries.length && !visible.length}<p>已加载记录中没有匹配结果</p>{/if}
  <div class="table-scroll">
    <table aria-label="历史查询"><thead><tr><th>时间</th><th>连接</th><th>模式</th><th>结果</th><th>SQL</th><th>操作</th></tr></thead>
      <tbody>{#each visible as entry (entry.id)}
        <tr><td>{new Date(entry.created_at).toLocaleString()}</td><td>{entry.name ?? entry.connection}</td>
          <td><span class="history-mode mode-{entry.mode}">{modeLabel(entry.mode)}</span></td>
          <td>{labels[entry.status] ?? entry.status}{#if entry.row_count !== null || entry.elapsed_ms !== null}
            <small class="history-stats">{entry.row_count !== null ? entry.row_count + ' 行' : ''}{entry.elapsed_ms !== null ? (entry.row_count !== null ? ' · ' : '') + entry.elapsed_ms + ' ms' : ''}</small>{/if}</td><td class="history-sql">{@html highlight(entry.sql, search)}</td>
          <td><button class="secondary" onclick={() => onSelect(entry)}>打开为新标签</button>
            <button class="secondary" type="button" onclick={() => void copySql(entry)}>{copiedId === entry.id ? '已复制' : '复制 SQL'}</button></td></tr>
      {/each}</tbody>
    </table>
  </div>
  {#if cursor}<button class="secondary" disabled={loading} onclick={() => load(true)}>加载更多</button>{/if}
</section>
