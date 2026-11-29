<script>
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows as rows } from '../../shared/display.js';
  let query = $state('');
  let { data, open, refreshPage, refreshing } = $props();
  const connectionRows = $derived(data.connections);
  const groupRows = $derived((data?.groups ?? []).map(row => ({
    ...row, cells:[row.name, row.members.length, row.members.map(id => connectionRows.find(c => c.id === id)?.name).filter(Boolean).join('、') || '—']
  })));
</script>

<ResourceList refresh={refreshPage} {refreshing} title="连接分组" bind:query rows={rows(groupRows,query)} columns={['组名','连接数','成员']} actions={groupActions} create={() => open('save_group')} />

{#snippet groupActions(row)}
  <button class="secondary" onclick={() => open('save_group',row)}>编辑</button>
  <button class="secondary destructive" onclick={() => open('delete_group',row)}>删除</button>
{/snippet}
