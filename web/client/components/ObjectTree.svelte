<script>
  import { api } from '../../shared/api.js';

  let { connection, onObject, canBrowse } = $props();
  let schemas = $state(null);
  let expanded = $state({});
  let error = $state('');
  let loading = $state(false);

  async function browse(kind, schema) {
    return api('/api/connections/metadata', { connection: connection.id, kind, schema });
  }

  async function load() {
    if (loading) return;
    loading = true;
    error = '';
    try {
      schemas = (await browse('namespaces')).rows;
      expanded = {};
    } catch (failure) { error = failure.message; }
    finally { loading = false; }
  }

  async function toggle(schema) {
    if (expanded[':' + schema]) {
      delete expanded[':' + schema];
      return;
    }
    expanded[':' + schema] = { loading: true, objects: [], error: '' };
    const entry = expanded[':' + schema];
    try { entry.objects = (await browse('objects', schema)).rows; }
    catch (failure) { entry.error = failure.message; }
    finally { entry.loading = false; }
  }
</script>

{#if canBrowse}
  <div class="object-tree">
    <button class="secondary" disabled={loading} onclick={load}>{schemas ? '刷新对象' : '展开对象'}</button>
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
            {#each expanded[':' + schema].objects as [object, kind] (object)}
              <button class="secondary" title={kind} onclick={() => onObject(schema, object)}>{object}</button>
            {/each}
          </div>
        {/if}
      </div>
    {/each}
  </div>
{/if}
