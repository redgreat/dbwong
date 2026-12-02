<script>
  import { api } from '../shared/api.js';

  // 本地 Agent：页面持有模型端点与个人 Token，按轮次调用工具并展示步骤与待批准交互。
  let { username = '' } = $props();
  const storageKey = (suffix) => `dbwong-agent:${username}:${suffix}`;
  function stored(suffix, fallback = '') {
    try {
      return localStorage.getItem(storageKey(suffix)) ?? fallback;
    } catch {
      return fallback;
    }
  }
  function persist(suffix, value) {
    try {
      localStorage.setItem(storageKey(suffix), value);
    } catch {}
  }

  let endpoint = $state(stored('endpoint'));
  let model = $state(stored('model'));
  let token = $state(stored('token'));
  let maxTurns = $state(Number(stored('turns', '6')) || 6);
  let prompt = $state('');
  let steps = $state([]);
  let running = $state(false);
  let notice = $state('');
  let approval = $state(null);

  const SYSTEM = '你是数据库运维助手，只能使用提供的工具查询数据，不要编造结果。';
  const TOOLS = [
    { type: 'function', function: { name: 'list_connections', description: '列出当前账号可用的数据库连接', parameters: { type: 'object', properties: {}, required: [] } } },
    { type: 'function', function: { name: 'list_objects', description: '列出指定连接的对象（schema 与表）', parameters: { type: 'object', properties: { connection: { type: 'string', description: '连接 ID' } }, required: ['connection'] } } },
    { type: 'function', function: { name: 'describe_object', description: '查看指定对象的字段结构', parameters: { type: 'object', properties: { connection: { type: 'string' }, schema: { type: 'string' }, table: { type: 'string' } }, required: ['connection', 'schema', 'table'] } } },
    { type: 'function', function: { name: 'read_query', description: '在指定连接上执行只读 SQL', parameters: { type: 'object', properties: { connection: { type: 'string' }, sql: { type: 'string' } }, required: ['connection', 'sql'] } } },
  ];

  async function chat(messages) {
    const response = await fetch(String(endpoint).replace(/\/+$/, '') + '/chat/completions', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: 'Bearer ' + token },
      body: JSON.stringify({ model, messages, tools: TOOLS, temperature: 0 }),
    });
    if (!response.ok) throw new Error('模型返回 HTTP ' + response.status);
    const payload = await response.json();
    return payload.choices?.[0]?.message ?? {};
  }

  async function runTool(name, args) {
    const tool = name === 'list_connections'
      ? 'list_connections'
      : name === 'list_objects'
        ? 'list_objects'
        : name === 'describe_object'
          ? 'describe_object'
          : 'read_query';
    const payload = { tool };
    if (args.connection) payload.connection = String(args.connection);
    if (args.schema) payload.schema = String(args.schema);
    if (args.table) payload.table = String(args.table);
    if (args.sql !== undefined) payload.sql = String(args.sql);
    try {
      return { ok: true, data: await api('/api/agent/tool-calls', payload) };
    } catch (error) {
      return { ok: false, error: error.message };
    }
  }

  function safeJson(text) {
    try {
      return JSON.parse(text);
    } catch {
      return {};
    }
  }

  function askApproval(calls) {
    return new Promise((resolve) => {
      approval = { calls, resolve };
    });
  }
  function decide(allow) {
    const resolve = approval?.resolve;
    approval = null;
    resolve?.(allow);
  }

  async function run() {
    if (running || !prompt.trim()) return;
    if (!endpoint.trim() || !model.trim() || !token.trim()) {
      notice = '请先填写模型端点、模型和 Token。';
      return;
    }
    persist('endpoint', endpoint);
    persist('model', model);
    persist('token', token);
    persist('turns', String(maxTurns));
    running = true;
    notice = '';
    const userPrompt = prompt.trim();
    prompt = '';
    steps = [...steps, { id: crypto.randomUUID(), kind: 'user', text: userPrompt }];
    let messages = [
      { role: 'system', content: SYSTEM },
      { role: 'user', content: userPrompt },
    ];
    try {
      for (let turn = 0; turn < maxTurns; turn += 1) {
        const message = await chat(messages);
        messages.push(message);
        const calls = Array.isArray(message.tool_calls) ? message.tool_calls : [];
        steps = [
          ...steps,
          {
            id: crypto.randomUUID(),
            kind: 'assistant',
            text: message.content || '',
            calls: calls.map((call) => ({ ...call, status: 'pending' })),
          },
        ];
        if (!calls.length) break;
        const allow = await askApproval(calls);
        if (!allow) {
          steps = [...steps, { id: crypto.randomUUID(), kind: 'notice', text: '已取消本轮工具调用。' }];
          break;
        }
        for (const call of calls) {
          const result = await runTool(call.function?.name, safeJson(call.function?.arguments ?? '{}'));
          steps = [
            ...steps,
            { id: crypto.randomUUID(), kind: 'tool', name: call.function?.name, args: call.function?.arguments, result },
          ];
          messages.push({
            role: 'tool',
            tool_call_id: call.id,
            content: JSON.stringify(result.data ?? { error: result.error }),
          });
        }
      }
    } catch (error) {
      steps = [...steps, { id: crypto.randomUUID(), kind: 'notice', text: '执行失败：' + error.message }];
    } finally {
      running = false;
    }
  }
</script>

<section class="agent-page" aria-label="AI 助手">
  <div class="panel-heading">
    <h2>AI 助手</h2>
    <p>工具调用会在执行前请求你批准；Token 仅保存在本机浏览器。</p>
  </div>
  <div class="agent-settings">
    <label>模型端点<input bind:value={endpoint} placeholder="https://host/v1" spellcheck="false"></label>
    <label>模型<input bind:value={model} placeholder="模型名称" spellcheck="false"></label>
    <label>Token<input bind:value={token} type="password" placeholder="个人 Token" spellcheck="false"></label>
    <label>最大轮次<input type="number" min="1" max="12" bind:value={maxTurns}></label>
  </div>
  {#if notice}<p role="alert">{notice}</p>{/if}
  <div class="row-actions">
    <textarea aria-label="AI 提示" rows="3" placeholder="例如：统计 ui-target 里最大的三张表"
      bind:value={prompt} disabled={running || !!approval}></textarea>
    <button type="button" disabled={running || !!approval || !prompt.trim()} onclick={run}>运行</button>
  </div>

  {#if approval}
    <div class="agent-approval" role="dialog" aria-label="工具调用确认">
      <h3>待批准的工具调用</h3>
      <ul>
        {#each approval.calls as call (call.id)}
          <li><strong>{call.function?.name}</strong><code>{call.function?.arguments}</code></li>
        {/each}
      </ul>
      <div class="row-actions">
        <button type="button" onclick={() => decide(true)}>允许执行</button>
        <button class="secondary" type="button" onclick={() => decide(false)}>拒绝</button>
      </div>
    </div>
  {/if}

  <ol class="agent-steps">
    {#each steps as step (step.id)}
      <li class="agent-step agent-{step.kind}">
        {#if step.kind === 'user'}
          <p><strong>我</strong>{step.text}</p>
        {:else if step.kind === 'assistant'}
          <p><strong>助手</strong>{step.text || '（准备调用工具）'}</p>
          {#if step.calls?.length}
            <ul>
              {#each step.calls as call (call.id)}
                <li><span class="agent-tool">{call.function?.name}</span><code>{call.function?.arguments}</code></li>
              {/each}
            </ul>
          {/if}
        {:else if step.kind === 'tool'}
          <div>
            <p><span class="agent-tool">{step.name}</span>
              {#if step.result?.ok}<span class="agent-ok">成功</span>{:else}<span class="agent-failed">失败</span>{/if}
            </p>
            <pre>{JSON.stringify(step.result?.data ?? { error: step.result?.error }, null, 2)}</pre>
          </div>
        {:else}
          <p>{step.text}</p>
        {/if}
      </li>
    {/each}
  </ol>
</section>
