<script>
  import Modal from '../shared/components/Modal.svelte';
  import { api } from '../shared/api.js';
  import { levels, toolNames } from './catalog.js';
  let { modal, data, onClose, onSaved, onToolChange } = $props();
  const connectionRows = $derived(data?.connections ?? []);
  const accountRows = $derived(data?.accounts ?? []);
  const groupRows = $derived(data?.groups ?? []);
  let busy = $state(false);
  let modalError = $state('');
  function close() { if (!busy) onClose(); }
  const actions = {
    connection: '新增连接', edit_connection: '编辑连接', delete_connection: '删除连接',
    account: '新增账号', account_status: '修改账号状态', reset_password: '重置密码',
    grant: '分配连接', revoke: '撤销授权', group_grant:'分配分组', group_revoke:'撤销分组', save_group:'维护分组', delete_group:'删除分组', sources:'编辑来源', tool_grant:'分配工具', tool_revoke:'撤销工具', session_hours: '编辑会话设置'
  };
  const defaultPorts = {mysql:3306, postgres:5432, mssql:1433, mongo:27017, redis:6379};
  let engine = $state('mysql');
  let port = $state(3306);
  function selectEngine(event) {
    engine = event.currentTarget.value;
    port = defaultPorts[engine];
  }
  async function save(event) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    modalError = '';
    const fields = Object.fromEntries(new FormData(event.currentTarget));
    const {action, row} = modal;
    const payload = { ...fields, action: action === 'revoke' ? 'grant' : action };
    if (action === 'connection') {
      const {host, port, database, username, password} = fields;
      payload.parameters = {host, port:Number(port), database, username, password};
      for (const key of ['host','port','database','username','password']) delete payload[key];
    }
    if (action === 'edit_connection' || action === 'delete_connection') payload.id = row.id;
    if (action === 'edit_connection') payload.enabled = fields.enabled === 'yes';
    if (action === 'account_status' || action === 'reset_password') payload.account = row.id;
    if (action === 'account_status') payload.enabled = !row.enabled;
    if (action === 'grant' || action === 'revoke') {
      payload.account = (row?.account ?? fields.account);
      payload.connection = (fields.connection ?? row?.connection);
      payload.allow = action === 'grant';
    }
    if (action === 'group_grant' || action === 'group_revoke') {
      payload.action = 'group_grant';
      payload.account = row.account;
      payload.group = (fields.group ?? row.group);
      payload.level = action === 'group_revoke' ? null : fields.level;
    }
    if (action === 'save_group') {
      payload.id = row?.id;
      payload.members = new FormData(event.currentTarget).getAll('member');
      delete payload.member;
    }
    if (action === 'delete_group') payload.id = row.id;
    if (action === 'session_hours') payload.hours = Number(fields.hours);
    try {
      if (action === 'tool_grant' || action === 'tool_revoke') {
        await api('/api/admin/tools', {
          account:(row?.account ?? fields.account),
          connection:(row?.connection ?? fields.connection),
          tool:row?.tool ?? fields.tool, allow:action === 'tool_grant'
        });
        onToolChange();
      } else if (action === 'sources') {
        await api('/api/admin/sources', {
          connection: row.id, networks: fields.networks.split(/[\s,]+/).filter(Boolean)
        });
      } else {
        await api('/api/admin', payload);
      }
      onSaved();
    } catch (error) {
      modalError = error.message;
    } finally { busy = false; }
  }
</script>

<Modal title={actions[modal.action]} {close} wide={['connection', 'account', 'grant', 'edit_connection', 'save_group', 'group_grant'].includes(modal.action)}>
  <form onsubmit={save} autocomplete="off">
    {#if modal.action === 'connection' || modal.action === 'edit_connection'}
      <label>名称<input name="name" required maxlength="100" value={modal.row?.name ?? ''}></label>
      {#if modal.action === 'connection'}
        <label>引擎<select name="engine" value={engine} onchange={selectEngine}>{#each Object.keys(defaultPorts) as kind}<option value={kind}>{kind}</option>{/each}</select></label>
        <label>主机<input name="host" required placeholder="db.example.internal"></label>
        <label>端口<input name="port" type="number" min="1" max="65535" bind:value={port} required></label>
        {#if engine === 'redis'}<label>数据库编号<input name="database" type="number" min="0" value="0" required></label>
        {:else}<label>数据库名<input name="database" required></label>{/if}
        <label>数据库用户名<input name="username" required={engine !== 'redis'} autocomplete="off"></label>
        <label>数据库密码<input name="password" type="password" autocomplete="new-password"></label>

      {/if}
      <label>环境<select name="environment" value={modal.row?.environment ?? 'test'}><option value="test">测试</option><option value="production">生产</option></select></label>
      {#if modal.action === 'connection'}<label class="full-field">描述<input name="description" maxlength="500"></label>{/if}
      {#if modal.action === 'edit_connection'}
        <label>状态<select name="enabled" value={modal.row.enabled ? 'yes' : 'no'}><option value="yes">启用</option><option value="no">停用</option></select></label>
      {/if}
      {#if modal.action === 'edit_connection'}<label class="full-field">新连接串（留空沿用）<input name="dsn" type="password" autocomplete="new-password"></label>{/if}
    {:else if modal.action === 'account' || modal.action === 'reset_password'}
      {#if modal.action === 'account'}<label>账号<input name="name" required maxlength="100"></label>{:else}<p>重置 {modal.row.name} 的密码会结束该账号的现有会话。</p>{/if}
      <label>新密码（12–72 字节）<input name="password" type="password" required autocomplete="new-password"></label>
    {:else if modal.action === 'grant' || modal.action === 'group_grant'}
      {#if modal.action === 'grant'}
        <label>连接<select name="connection" value={modal.row.connection ?? ''} disabled={!!modal.row.connection} required><option value="">选择连接</option>{#each connectionRows as row}<option value={row.id}>{row.name}</option>{/each}</select></label>
      {:else}
        <label>连接分组<select name="group" value={modal.row.group ?? ''} disabled={!!modal.row.group} required><option value="">选择分组</option>{#each groupRows as row}<option value={row.id}>{row.name}</option>{/each}</select></label>
      {/if}
      <label>权限<select name="level" value={modal.row.level ?? 'read'}>{#each Object.entries(levels) as [value,label]}<option {value}>{label}</option>{/each}</select></label>
    {:else if modal.action === 'save_group'}
      <label>组名<input name="name" required maxlength="100" value={modal.row?.name ?? ''}></label>
      <label>组内连接<select name="member" multiple size="6" value={modal.row?.members ?? []}>{#each connectionRows as row}<option value={row.id}>{row.name}</option>{/each}</select></label>
    {:else if modal.action === 'delete_group'}
      <p>删除「{modal.row.name}」会撤销此分组产生的授权。</p>
    {:else if modal.action === 'group_revoke'}
      <p>确认撤销「{modal.row.cells[1]}」分组授权？</p>
    {:else if modal.action === 'tool_grant'}
      <label>账号<select name="account" required><option value="">选择账号</option>{#each accountRows as row}<option value={row.id}>{row.name}</option>{/each}</select></label>
      <label>连接<select name="connection" required><option value="">选择连接</option>{#each connectionRows.filter(row => row.engine === 'postgres') as row}<option value={row.id}>{row.name}</option>{/each}</select></label>
      <label>工具<select name="tool">{#each Object.entries(toolNames) as [value,label]}<option {value}>{label}</option>{/each}</select></label>
    {:else if modal.action === 'tool_revoke'}
      <p>确认撤销 {modal.row.cells[0]} 在 {modal.row.cells[1]} 上的「{modal.row.cells[2]}」权限？</p>
    {:else if modal.action === 'sources'}
      <p>每行填写一个 IPv4、IPv6 或 CIDR 网段。清空后取消此连接的来源限制。</p>
      <label>{modal.row.name}<textarea name="networks" rows="6" value={(modal.row.sources ?? []).join('\n')}></textarea></label>
    {:else if modal.action === 'session_hours'}
      <label>新登录会话有效期（小时）<input name="hours" type="number" min="1" max="168" value={data.session_hours} required></label>
    {:else if modal.action === 'delete_connection'}
      <p>删除「{modal.row.name}」将清除保存的凭据并撤销现有授权，审计记录继续保留。</p>
    {:else if modal.action === 'revoke'}
      <p>确认撤销「{modal.row.cells[1]}」的直接授权？</p>
    {:else if modal.action === 'account_status'}
      <p>{modal.row.enabled ? '停用并结束当前会话' : '恢复登录'}：{modal.row.name}</p>
    {/if}
    {#if modalError}<p role="alert">{modalError}</p>{/if}
    <div class="row-actions"><button class="secondary" type="button" disabled={busy} onclick={close}>取消</button><button disabled={busy}>{modal.action === 'delete_connection' ? '确认删除' : '确认'}</button></div>
  </form>
</Modal>
