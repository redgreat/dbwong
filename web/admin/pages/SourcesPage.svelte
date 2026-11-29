<script>
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows as rows } from '../../shared/display.js';
  let query = $state('');
  import { api } from '../../shared/api.js';
  import { onMount } from 'svelte';
  let { data, open, refreshPage, refreshing, report } = $props();
  let callerIp = $state(null);
  const connectionRows = $derived(data.connections);
  async function loadCaller() {
    try { callerIp = (await api('/api/admin/sources')).ip; }
    catch (error) { report(error.message); }
  }
  async function refreshSources() {
    await refreshPage();
    await loadCaller();
  }
  onMount(() => { void loadCaller(); });
</script>

<ResourceList refresh={refreshSources} {refreshing} title="来源管控" bind:query
  rows={rows(connectionRows.map(row => ({...row,cells:[row.name,(row.sources ?? []).join('、') || '不限来源']})),query)}
  columns={['连接','允许的地址或网段']} actions={sourceActions} extra={sourceInfo}/>

{#snippet sourceInfo()}
  <p class="detail-actions">当前请求来源：{callerIp ?? '未识别'}</p>
{/snippet}
{#snippet sourceActions(row)}
  <button class="secondary" onclick={() => open('sources', row)}>编辑</button>
{/snippet}
