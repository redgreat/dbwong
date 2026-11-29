<script>
  import { api } from '../../shared/api.js';

  let { connection } = $props();
  const mongo = $derived(connection.engine === 'mongo');
  let listed = $state(null);
  let detail = $state(null);
  let selected = $state(null);
  let pattern = $state('*');
  let filter = $state('{}');
  let projection = $state('');
  let sort = $state('');
  let busy = $state(false);
  let error = $state('');

  async function browse(kind, fields, apply) {
    if (busy) return;
    busy = true;
    error = '';
    try {
      const result = await api('/api/connections/browse', {connection:connection.id,kind,...fields});
      apply(result.data);
    } catch (failure) { error = failure.message; }
    finally { busy = false; }
  }

  function list(cursor = '0') {
    void browse(mongo ? 'collections' : 'keys', mongo ? {} : {pattern,cursor}, value => {listed=value;});
  }

  function select(name) {
    selected = name;
    detail = null;
    if (!mongo) readKey();
  }

  function readKey(cursor = '0') {
    void browse('key',{key:selected,cursor},value => {detail=value;});
  }

  function find(offset = 0) {
    const fields={collection:selected,offset};
    try {
      for (const [key,text] of Object.entries({filter,projection,sort})) {
        if (!text.trim()) continue;
        const value = JSON.parse(text);
        if (!value || Array.isArray(value) || typeof value !== 'object') throw Error();
        fields[key]=value;
      }
    } catch {error='过滤、投影和排序须填写 JSON 对象。';return;}
    void browse('documents',fields,value => {detail=value;});
  }

  function indexes() {
    void browse('indexes',{collection:selected},value => {detail=value;});
  }
</script>

<section aria-label={mongo ? '文档浏览' : '键浏览'} class="workbench-browser">
  {#if !mongo}<label>键匹配<input bind:value={pattern} placeholder="例如 cache:*"></label>{/if}
  <div class="row-actions">
    <button disabled={busy} onclick={() => list()}>{mongo ? '列出集合' : '扫描键'}</button>
    {#if !mongo && listed?.next_cursor && listed.next_cursor !== '0'}
      <button class="secondary" disabled={busy} onclick={() => list(listed.next_cursor)}>下一批键</button>
    {/if}
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if busy}<p role="status">正在读取…</p>{/if}
  {#if listed}
    {#if listed.database}<p>默认库：{listed.database}</p>{/if}
    <div class="row-actions">
      {#each listed.items as name}
        <button class="secondary" aria-pressed={selected === name} disabled={busy} onclick={() => select(name)}>{name}</button>
      {:else}<p>这一批没有记录。</p>{/each}
    </div>
  {/if}
  {#if selected !== null}
    <h2>{selected}</h2>
    {#if mongo}
      <label>过滤条件<input bind:value={filter}></label>
      <label>字段投影<input bind:value={projection}></label>
      <label>排序<input bind:value={sort}></label>
      <div class="row-actions">
        <button disabled={busy} onclick={() => find()}>查询文档</button>
        <button class="secondary" disabled={busy} onclick={indexes}>查看索引</button>
        {#if detail?.next_offset !== undefined && detail.next_offset !== null}
          <button class="secondary" disabled={busy} onclick={() => find(detail.next_offset)}>下一页</button>
        {/if}
      </div>
    {/if}
    {#if detail}
      {#if !mongo}<p>类型：{detail.type} · TTL：{detail.ttl === -2 ? '键已失效' : detail.ttl === -1 ? '无过期时间' : detail.ttl + ' 秒'}</p>{/if}
      <pre class="script-body">{JSON.stringify(detail.items, null, 2)}</pre>
      {#if !mongo && detail.next_cursor}
        <button class="secondary" disabled={busy} onclick={() => readKey(detail.next_cursor)}>继续读取</button>
      {/if}
    {/if}
  {/if}
</section>
