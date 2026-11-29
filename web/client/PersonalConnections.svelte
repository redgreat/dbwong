<script>
  import ResourceList from '../shared/components/ResourceList.svelte';
  import { filterRows, environment } from '../shared/display.js';
  let { connections, refreshPage, refreshing } = $props();
  let query = $state('');
</script>
<ResourceList title="我的连接" bind:query refresh={refreshPage} {refreshing}
  rows={filterRows(connections.map(row => ({cells:[row.name,row.engine,environment(row.environment)]})),query)}
  columns={['名称','引擎','环境']} />
