<script>
  import { tick, untrack } from 'svelte';
  import { api } from '../../shared/api.js';

  let { connection, onObject, onQuery, onCopy, activeObject, canBrowse } = $props();
  let schemas = $state(null);
  let expanded = $state({});
  let error = $state('');
  let loading = $state(false);
  let filter = $state('');
  let objectMenu = $state(null);
  let tree = $state();
  function groups(objects) {
    const needle = filter.trim().toLowerCase();
    const found = new Map();
    for (const [name, type] of objects) {
      if (needle && !name.toLowerCase().includes(needle)) continue;
      const kind = /view/i.test(type) ? '视图' : /table/i.test(type) ? '表' : '其他对象';
      if (!found.has(kind)) found.set(kind, []);
      found.get(kind).push([name,type]);
    }
    return [...found];
  }

  async function browse(kind, schema) {
    return api('/api/connections/metadata', { connection: connection.id, kind, schema });
  }

  $effect(() => { if (canBrowse) untrack(() => { if (!schemas && !loading) void load(); }); });

  async function load() {
    if (loading) return;
    loading = true;
    error = '';
    try {
      schemas = (await browse('namespaces')).rows;
      expanded = {};
      objectMenu = null;
    } catch (failure) { error = failure.message; }
    finally { loading = false; }
  }

  async function expand(schema) {
    const key = ':' + schema;
    expanded[key] = { loading: true, objects: [], error: '' };
    const entry = expanded[key];
    try { entry.objects = (await browse('objects', schema)).rows; }
    catch (failure) { entry.error = failure.message; }
    finally { entry.loading = false; }
  }

  function toggle(schema) {
    if (expanded[':' + schema]) delete expanded[':' + schema];
    else void expand(schema);
  }

  async function locate() {
    if (!activeObject) return;
    const {schema,object} = activeObject;
    filter = '';
    if (!expanded[':' + schema] || expanded[':' + schema].error) await expand(schema);
    if (activeObject?.schema !== schema || activeObject?.object !== object) return;
    await tick();
    const target = tree?.querySelector('.object-row > [aria-pressed="true"]');
    target?.scrollIntoView({block:'nearest'});
    target?.focus({preventScroll:true});
  }
</script>

{#if canBrowse}
  <div class="object-tree" bind:this={tree}>
    <button class="secondary" disabled={loading} onclick={load}>{schemas ? '刷新对象' : '展开对象'}</button>
    {#if activeObject}<button class="secondary" disabled={loading || expanded[':' + activeObject.schema]?.loading} onclick={locate}>定位当前对象</button>{/if}
    {#if schemas?.length}<input aria-label="筛选已展开的对象" placeholder="筛选已展开的对象" bind:value={filter}>{/if}
    {#if loading}<p role="status">正在加载对象…</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#if schemas?.length === 0}<p>没有可浏览的命名空间。</p>{/if}
    {#each schemas ?? [] as [schema] (schema)}
      <div>
        <button class="secondary" aria-expanded={!!expanded[':' + schema]} onclick={() => toggle(schema)}>{schema}</button>
        {#if expanded[':' + schema]}
          <div class="tree-children">
            {#if expanded[':' + schema].loading}<p>加载中…</p>
            {:else if expanded[':' + schema].error}<p role="alert">{expanded[':' + schema].error}</p>
            {:else if !expanded[':' + schema].objects.length}<p>暂无对象</p>{/if}
            {#each groups(expanded[':' + schema].objects) as [group, objects] (group)}
              <small class="object-kind">{group} · {objects.length}</small>
              {#each objects as [object, kind] (object)}
                <div class="object-row">
                  <button class="secondary" title={kind}
                    aria-pressed={activeObject?.schema === schema && activeObject?.object === object}
                    onclick={() => { objectMenu = null; onObject(schema, object); }}>{object}</button>
                  <button class="secondary" aria-label={'操作 ' + object}
                    aria-expanded={objectMenu?.schema === schema && objectMenu?.object === object}
                    onclick={() => { objectMenu = objectMenu?.schema === schema && objectMenu?.object === object ? null : {schema, object}; }}>⋯</button>
                </div>
                {#if objectMenu?.schema === schema && objectMenu?.object === object}
                  <div class="object-actions">
                    <button class="secondary" onclick={() => { objectMenu = null; onQuery(schema, object); }}>新建查询草稿</button>
                    <button class="secondary" onclick={() => { objectMenu = null; onCopy(schema, object); }}>复制限定对象名</button>
                  </div>
                {/if}
              {/each}
            {:else}
              {#if filter.trim() && expanded[':' + schema].objects.length}<p>没有匹配对象</p>{/if}
            {/each}
          </div>
        {/if}
      </div>
    {/each}
  </div>
{/if}
