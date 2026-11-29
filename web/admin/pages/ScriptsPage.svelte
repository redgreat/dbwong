<script>
  import ResourceList from '../../shared/components/ResourceList.svelte';
  import { filterRows as rows } from '../../shared/display.js';
  let query = $state('');
  import { api } from '../../shared/api.js';
  import { onMount } from 'svelte';
  import './scripts.css';
  let { report } = $props();
  let scripts = $state([]);
  let scriptCursor = $state(null);
  let scriptDetail = $state(null);
  let scriptLoading = $state(false);
  async function loadScripts(append = false) {
    if (scriptLoading) return;
    scriptLoading = true;
    try {
      const page = await api('/api/admin/scripts' + (append ? '?before=' + scriptCursor : ''));
      scripts = append ? [...scripts, ...page.entries] : page.entries;
      scriptCursor = page.next_before;
    } catch (error) { report(error.message); }
    finally { scriptLoading = false; }
  }
  async function inspectScript(row, version = row.revision) {
    if (scriptLoading) return;
    scriptLoading = true;
    try {
      const result = await api('/api/admin/scripts/' + row.id + '/revisions/' + version);
      scriptDetail = {row, ...result};
    } catch (error) { report(error.message); }
    finally { scriptLoading = false; }
  }
  onMount(() => { void loadScripts(); });
</script>

{#if scriptDetail}
  <section>
    <div class="panel-heading"><h2>{scriptDetail.title} · v{scriptDetail.revision}</h2><button class="secondary" onclick={() => {scriptDetail=null}}>返回列表</button></div>
    <p>{scriptDetail.row.owner} · {scriptDetail.engine}</p>
    <pre class="script-body">{scriptDetail.body}</pre>
    <div class="row-actions">
      <button class="secondary" disabled={scriptLoading || scriptDetail.revision <= 1} onclick={() => inspectScript(scriptDetail.row, scriptDetail.revision - 1)}>上一版本</button>
      <button class="secondary" disabled={scriptLoading || scriptDetail.revision >= scriptDetail.row.revision} onclick={() => inspectScript(scriptDetail.row, scriptDetail.revision + 1)}>下一版本</button>
    </div>
  </section>
{:else}
  <ResourceList title="脚本管理" bind:query refresh={() => loadScripts()} refreshing={scriptLoading}
    rows={rows(scripts.map(row => ({...row,cells:[row.title,row.owner,row.engine,row.revision]})),query)}
    columns={['名称','账号','引擎','版本']} actions={scriptActions} more={scriptMore}/>
{/if}

{#snippet scriptActions(row)}
  <button class="secondary" disabled={scriptLoading} onclick={() => inspectScript(row)}>查看版本</button>
{/snippet}
{#snippet scriptMore()}
  {#if scriptCursor}<button class="secondary" disabled={scriptLoading} onclick={() => loadScripts(true)}>加载更多</button>{/if}
{/snippet}
