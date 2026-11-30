<script>
  import ResourceList from '../../shared/components/ResourceList.svelte';
  let query = $state('');
  import { api } from '../../shared/api.js';
  import { onMount } from 'svelte';
  import './scripts.css';
  let { report } = $props();
  let scripts = $state([]);
  let scriptCursor = $state(null);
  let activeQuery = $state('');
  let scriptDetail = $state(null);
  let catalog = $state(null);
  let versionCursor = $state(null);
  const dateFormat = new Intl.DateTimeFormat('zh-CN', {dateStyle:'medium',timeStyle:'short'});
  let scriptLoading = $state(false);
  async function loadScripts(append = false) {
    if (scriptLoading) return;
    scriptLoading = true;
    try {
      const params = new URLSearchParams();
      const search = append ? activeQuery : query;
      if (search) params.set('q', search);
      if (append) params.set('before', scriptCursor);
      const page = await api('/api/admin/scripts' + (params.size ? '?' + params : ''));
      scripts = append ? [...scripts, ...page.entries] : page.entries;
      scriptCursor = page.next_before;
      activeQuery = search;
    } catch (error) { report(error.message); }
    finally { scriptLoading = false; }
  }
  async function loadCatalog(append = false) {
    if (scriptLoading) return;
    scriptLoading = true;
    try {
      const page = await api('/api/admin/scripts/' + scriptDetail.row.id + '/revisions' + (append ? '?before=' + versionCursor : ''));
      catalog = append ? [...catalog, ...page.entries] : page.entries;
      versionCursor = page.next_before;
    } catch (error) { report(error.message, true); }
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
    <div class="panel-heading"><h2>{scriptDetail.title} · v{scriptDetail.revision}</h2><div class="row-actions">
      <button class="secondary" disabled={scriptLoading} onclick={() => {scriptDetail=null; catalog=null}}>返回列表</button>
      <button class="secondary" disabled={scriptLoading} onclick={() => catalog ? catalog=null : loadCatalog()}>{catalog ? '收起版本目录' : '版本目录'}</button>
      <button class="secondary" disabled={scriptLoading || scriptDetail.revision <= 1} onclick={() => inspectScript(scriptDetail.row, scriptDetail.revision - 1)}>上一版本</button>
      <button class="secondary" disabled={scriptLoading || scriptDetail.revision >= scriptDetail.row.revision} onclick={() => inspectScript(scriptDetail.row, scriptDetail.revision + 1)}>下一版本</button>
    </div></div>
    <p>{scriptDetail.row.owner} · {scriptDetail.engine}</p>
    {#if catalog}
      <div class="table-scroll script-catalog">
        <table aria-label="版本目录">
          <thead><tr><th scope="col">版本</th><th scope="col">标题</th><th scope="col">保存时间</th><th scope="col">操作</th></tr></thead>
          <tbody>
            {#each catalog as version (version.revision)}
              <tr><td>v{version.revision}</td><td>{version.title}</td><td>{dateFormat.format(version.created_at * 1000)}</td><td>
                <button class="secondary" disabled={scriptLoading || scriptDetail.revision === version.revision} onclick={() => inspectScript(scriptDetail.row, version.revision)}>查看</button>
              </td></tr>
            {/each}
          </tbody>
        </table>
      </div>
      {#if versionCursor}<button class="secondary" disabled={scriptLoading} onclick={() => loadCatalog(true)}>加载更早版本</button>{/if}
    {/if}
    <pre class="script-body">{scriptDetail.body}</pre>
  </section>
{:else}
  <ResourceList title="脚本管理" bind:query onSearch={() => loadScripts()} refresh={() => loadScripts()} refreshing={scriptLoading}
    rows={scripts.map(row => ({...row,cells:[row.title,row.owner,row.engine,row.revision]}))}
    columns={['名称','账号','引擎','版本']} actions={scriptActions} more={scriptMore}/>
{/if}

{#snippet scriptActions(row)}
  <button class="secondary" disabled={scriptLoading} onclick={() => inspectScript(row)}>查看版本</button>
{/snippet}
{#snippet scriptMore()}
  {#if scriptCursor}<button class="secondary" disabled={scriptLoading} onclick={() => loadScripts(true)}>加载更多</button>{/if}
{/snippet}
