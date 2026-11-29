<script>
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows as rows } from '../../shared/display.js';
  let query = $state('');
  import { api } from '../../shared/api.js';
  import { toolNames } from '../catalog.js';
  let { data, open, report, revision } = $props();
  const accountRows = $derived(data.accounts);
  const connectionRows = $derived(data.connections);
  let toolGrants = $state([]);
  async function loadTools() {
    try { toolGrants = await api('/api/admin/tools'); }
    catch (error) { report(error.message); }
  }
  $effect(() => {
    // Reload after a grant is saved by the shared Admin dialog.
    if (revision >= 0) void loadTools();
  });
</script>

<ResourceList title="工具管理" bind:query refresh={loadTools}
  rows={rows(toolGrants.map(row => ({...row,cells:[accountRows.find(a => a.id === row.account)?.name ?? row.account,
    connectionRows.find(c => c.id === row.connection)?.name ?? row.connection, toolNames[row.tool]]})),query)}
  columns={['账号','连接','工具']} actions={toolActions} create={() => open('tool_grant')} />

{#snippet toolActions(row)}
  <button class="secondary destructive" onclick={() => open('tool_revoke',row)}>撤销</button>
{/snippet}
