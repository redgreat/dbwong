<script>
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows as rows } from '../../shared/display.js';
  let query = $state('');
  let { data, open, refreshPage, refreshing } = $props();
</script>

<ResourceList refresh={refreshPage} {refreshing} title="会话设置" bind:query rows={rows([{cells:['新登录会话有效期', data.session_hours + ' 小时']}], query)} columns={['设置项','当前值']} actions={settingsActions} />

{#snippet settingsActions(_row)}
  <button class="secondary" onclick={() => open('session_hours')}>编辑</button>
{/snippet}
