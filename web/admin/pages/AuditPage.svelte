<script>
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows as rows } from '../../shared/display.js';
  let { report } = $props();
  let selected = $state(null);
  let query = $state('');
  import { api } from '../../shared/api.js';
  import { onMount } from 'svelte';
  const labels = {
    'account.change_password':'修改个人密码','account.create':'创建账号','account.enable':'恢复账号','account.disable':'停用账号',
    'account.reset_password':'重置密码','connection.create':'登记连接','connection.edit':'修改连接',
    'query.denied':'拒绝查询','tool.denied':'拒绝工具调用','tool.grant':'分配工具','tool.revoke':'撤销工具','tool.start':'开始工具调用','tool.ok':'工具调用成功','tool.failed':'工具调用失败','tool.timeout':'工具调用超时','query.start':'开始查询','query.ok':'查询成功','query.cancelled':'查询已取消','query.failed':'查询失败','query.timeout':'查询超时','script.catalog':'查看脚本版本目录','script.inspect':'查看脚本版本','connection.delete':'删除连接','connection.sources':'修改连接来源规则','account.sources':'修改账号白名单','release.submit':'提交发布审核','release.ai_review':'生成 AI 审核建议','release.approve':'通过发布审核','release.reject':'驳回发布审核','group.save':'维护分组','group.delete':'删除分组','group.grant':'分配分组','group.revoke':'撤销分组','read.grant':'授予读取','read.revoke':'撤销读取',
    'settings.session_hours':'修改会话时长','probe.start':'开始探测','probe.ok':'探测成功',
    'probe.failed':'探测失败','probe.timeout':'探测超时',
    'excel.denied':'拒绝 Excel 操作','excel.import.start':'开始导入 Excel','excel.import.ok':'导入 Excel 成功','excel.import.failed':'导入 Excel 失败',
    'excel.export.start':'开始导出 Excel','excel.export.ok':'导出 Excel 成功','excel.export.failed':'导出 Excel 失败'
  };
  const dateFormat = new Intl.DateTimeFormat('zh-CN', { dateStyle:'medium', timeStyle:'medium' });
  let events = $state([]);
  let nextBefore = $state(null);
  let auditLoading = $state(false);

  let auditReviewOnly = $state(false);
  const auditStatuses = {cancel_unconfirmed:'取消待确认',cancelled:'已取消',pending:'等待回执',needs_review:'待核查',ok:'成功',failed:'失败',timeout:'超时'};
  async function loadAudit(append = false) {
    if (auditLoading) return;
    auditLoading = true;

    try {
      const params = new URLSearchParams();
      if (append) params.set('before', nextBefore);
      if (auditReviewOnly) params.set('status', 'needs_review');
      const page = await api('/api/audit?' + params);
      events = append ? [...events, ...page.events] : page.events;
      nextBefore = page.next_before;
    } catch (error) { report(error.message,true); }
    finally { auditLoading = false; }
  }
  onMount(() => { void loadAudit(); });
</script>

 {#if selected}
   <section>
     <div class="panel-heading"><h2>SQL 审计详情</h2><button class="secondary" onclick={() => { selected = null; }}>返回列表</button></div>
     <p>{selected.actor} · {selected.connection ?? '—'} · {selected.id}</p>
     <pre class="script-body">{selected.sql}</pre>
   </section>
 {:else}
 <ResourceList refresh={() => loadAudit()} refreshing={auditLoading} title="审计日志" bind:query
  rows={rows(events.map(event => ({...event,cells:[dateFormat.format(new Date(event.occurred_at)), event.actor, labels[event.action] ?? event.action, event.subject, event.connection ?? '—', event.request ?? '—', auditStatuses[event.status] ?? '—', event.summary ?? '—']})), query)}
  columns={['时间','操作人','操作','对象编号','连接','请求编号','状态','摘要']} toolbar={auditNotice} actions={actions} more={auditControls} empty={auditLoading ? '正在加载…' : '暂无匹配记录'} />

{/if}
{#snippet actions(row)}{#if row.sql}<button class="secondary" onclick={() => { selected = row; }}>查看 SQL</button>{/if}{/snippet}
{#snippet auditNotice()}
    <button class="secondary" aria-pressed={auditReviewOnly} disabled={auditLoading}
      onclick={() => { auditReviewOnly = !auditReviewOnly; void loadAudit(); }}>
      {auditReviewOnly ? '显示全部' : '仅看待核查'}
    </button>
{/snippet}
{#snippet auditControls()}
  <div class="row-actions">
    {#if nextBefore}<button class="secondary" disabled={auditLoading} onclick={() => loadAudit(true)}>加载更多</button>{/if}
  </div>
{/snippet}
