<script>
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows as rows } from '../../shared/display.js';
  let query = $state('');
  import { status } from '../../shared/display.js';
  import { api } from '../../shared/api.js';
  import { levels, toolNames } from '../catalog.js';
  let { data, open, refreshPage, refreshing, report, toolRevision } = $props();
  const connectionRows = $derived(data.connections);
  const groupRows = $derived(data.groups ?? []);
  const accountRows = $derived((data?.accounts ?? []).map(row => ({
    ...row, cells:[row.name, row.admin ? '管理员' : 'DBA', status(row.enabled)]
  })));
  let permissionAccount = $state(null);
  let tools = $state([]);
  $effect(() => {
    if (permissionAccount && toolRevision >= 0) api('/api/admin/tools?account=' + permissionAccount.id)
      .then(rows => { tools = rows; }).catch(error => report(error.message,true));
  });
  const grantRows = $derived([
    ...(data?.grants ?? []).map(([account, connection, level]) => ({
      account, connection, level, cells:['连接', connectionRows.find(row => row.id === connection)?.name ?? connection, levels[level ?? 'read']]
    })),
    ...(data?.group_grants ?? []).map(([account, group, level]) => ({
      account, group, level, cells:['分组', groupRows.find(row => row.id === group)?.name ?? group, levels[level]]
    })),
    ...tools.map(row => ({...row,cells:['MCP 工具',connectionRows.find(c => c.id === row.connection)?.name ?? row.connection,toolNames[row.tool]]}))
  ].filter(row => row.account === permissionAccount?.id));
</script>

{#if permissionAccount}
  <ResourceList title={permissionAccount.name + '的权限'} bind:query rows={rows(grantRows,query)} columns={['类型','对象','权限']} actions={grantActions} toolbar={permissionActions}/>
{:else}<ResourceList refresh={refreshPage} {refreshing} title="账号" bind:query rows={rows(accountRows, query)} columns={['账号','角色','状态']} actions={accountActions} create={() => open('account')} />{/if}

{#snippet accountActions(row)}
  <button class="secondary" onclick={() => {tools=[];permissionAccount=row;query=''}}>权限详情</button>
  {#if !row.admin}
    <button class="secondary" onclick={() => open('account_status', row)}>{row.enabled ? '停用' : '恢复'}</button>
    <button class="secondary" onclick={() => open('reset_password', row)}>重置密码</button>
  {/if}
{/snippet}
{#snippet permissionActions()}
  <button class="secondary" onclick={() => {permissionAccount=null;query=''}}>返回账号</button>
  <button class="secondary" onclick={() => open('sources',accountRows.find(row => row.id === permissionAccount.id))}>编辑白名单</button>
  <button class="secondary" onclick={() => open('tool_grant',{account:permissionAccount.id,name:permissionAccount.name})}>分配工具</button>
    <button onclick={() => open('grant',{account:permissionAccount.id})}>分配连接</button>
    <button onclick={() => open('group_grant',{account:permissionAccount.id})}>分配分组</button>
{/snippet}
{#snippet grantActions(row)}
  {#if row.tool}<button class="secondary destructive" onclick={() => open('tool_revoke',row)}>撤销</button>
  {:else}
  <button class="secondary" onclick={() => open(row.group ? 'group_grant' : 'grant',row)}>编辑</button>
  <button class="secondary destructive" onclick={() => open(row.group ? 'group_revoke' : 'revoke',row)}>撤销</button>
  {/if}
{/snippet}
