<script>
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows as rows } from '../../shared/display.js';
  let query = $state('');
  import { status } from '../../shared/display.js';
  import { levels } from '../catalog.js';
  let { data, open, refreshPage, refreshing } = $props();
  const connectionRows = $derived(data.connections);
  const groupRows = $derived(data.groups ?? []);
  const accountRows = $derived((data?.accounts ?? []).map(row => ({
    ...row, cells:[row.name, row.admin ? '管理员' : 'DBA', status(row.enabled)]
  })));
  let permissionAccount = $state(null);
  const grantRows = $derived([
    ...(data?.grants ?? []).map(([account, connection, level]) => ({
      account, connection, level, cells:['连接', connectionRows.find(row => row.id === connection)?.name ?? connection, levels[level ?? 'read']]
    })),
    ...(data?.group_grants ?? []).map(([account, group, level]) => ({
      account, group, level, cells:['分组', groupRows.find(row => row.id === group)?.name ?? group, levels[level]]
    }))
  ].filter(row => row.account === permissionAccount?.id));
</script>

{#if permissionAccount}
  <button class="secondary" onclick={() => {permissionAccount=null;query=''}}>返回账号</button>
  <ResourceList title={permissionAccount.name + '的权限'} bind:query rows={rows(grantRows,query)} columns={['类型','对象','权限']} actions={grantActions} extra={permissionActions}/>
{:else}<ResourceList refresh={refreshPage} {refreshing} title="账号" bind:query rows={rows(accountRows, query)} columns={['账号','角色','状态']} actions={accountActions} create={() => open('account')} />{/if}

{#snippet accountActions(row)}
  <button class="secondary" onclick={() => {permissionAccount=row;query=''}}>连接授权</button>
  {#if !row.admin}
    <button class="secondary" onclick={() => open('account_status', row)}>{row.enabled ? '停用' : '恢复'}</button>
    <button class="secondary" onclick={() => open('reset_password', row)}>重置密码</button>
  {/if}
{/snippet}
{#snippet permissionActions()}
  <div class="row-actions detail-actions">
    <button onclick={() => open('grant',{account:permissionAccount.id})}>分配连接</button>
    <button onclick={() => open('group_grant',{account:permissionAccount.id})}>分配分组</button>
  </div>
{/snippet}
{#snippet grantActions(row)}
  <button class="secondary" onclick={() => open(row.group ? 'group_grant' : 'grant',row)}>编辑</button>
  <button class="secondary destructive" onclick={() => open(row.group ? 'group_revoke' : 'revoke',row)}>撤销</button>
{/snippet}
