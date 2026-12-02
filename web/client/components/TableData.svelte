<script>
  import { api } from '../../shared/api.js';
  import { GRID_PAGE_SIZES, loadFreezeFirstColumn, loadPageSize, loadTableColumns, saveFreezeFirstColumn, savePageSize, saveTableColumns } from '../gridDensity.js';
  import Modal from '../../shared/components/Modal.svelte';

  let { connection, object, onExport, density = 'standard', username = '' } = $props();
  const tableKey = { connection: connection.id, schema: object.schema, object: object.object };
  let freeze = $state(loadFreezeFirstColumn(username));
  let pageSize = $state(loadPageSize(username));
  let hidden = $state(new Set(loadTableColumns(username, tableKey)));
  const shown = $derived((page?.columns ?? []).filter(([name]) => !hidden.has(name)));
  function toggleColumn(name, visible) {
    const next = new Set(hidden);
    if (visible) next.delete(name);
    else next.add(name);
    hidden = next;
    saveTableColumns(username, tableKey, [...next]);
  }
  function toggleFreeze(event) {
    freeze = event.currentTarget.checked;
    saveFreezeFirstColumn(username, freeze);
  }
  function changePageSize(event) {
    pageSize = Number(event.currentTarget.value);
    savePageSize(username, pageSize);
    void load(0);
  }
  let page = $state(null);
  let offset = $state(0);
  let sort = $state('');
  let descending = $state(false);
  let filterColumn = $state('');
  let filter = $state('');
  let busy = $state(false);
  let message = $state('');
  let editor = $state(null);
  let preview = $state('');
  let error = $state('');

  function cells(row) {
    return JSON.parse(row, (_key, value, context) =>
      typeof value === 'number' && context?.source ? context.source : value);
  }

  function display(value) {
    if (value === null || value === undefined) return 'NULL';
    return typeof value === 'object' ? JSON.stringify(value) : String(value);
  }

  function request(kind, fields) {
    return api('/api/connections/table', {
      connection:connection.id, schema:object.schema, table:object.object, kind, ...fields
    });
  }

  async function load(next = 0) {
    if (busy) return;
    busy = true;
    message = '';
    try {
      const result = await request('browse', {
        offset:next, limit:pageSize, sort:sort || null, descending, filter_column:filterColumn || null, filter
      });
      page = result.data;
      offset = next;
    } catch (failure) { message = failure.message; }
    finally { busy = false; }
  }

  function edit(action, original = null) {
    editor = {action, original, values:'{}'};
    preview = '';
    error = '';
  }

  function close() { if (!busy) editor = null; }

  async function save(event) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    error = '';
    const apply = Boolean(preview);
    try {
      const result = await request('edit', {...editor,apply});
      if (!apply) preview = result.data.sql;
      else editor = null;
    } catch (failure) {
      error = failure.status === 409 ? '记录已变化，请刷新后重试。' : failure.message;
    } finally { busy = false; }
    if (apply && !editor) await load(offset);
  }
</script>

<section class="workbench-browser" aria-label="表数据">
  <div class="panel-heading">
    <h2>表数据</h2>
    <div class="row-actions">
      <label class="result-freeze"><input type="checkbox" checked={freeze} onchange={toggleFreeze}>冻结首列</label>
      <details class="result-columns"><summary>显示列</summary>
        {#each page?.columns ?? [] as [name] (name)}
          <label><input type="checkbox" checked={!hidden.has(name)} disabled={!hidden.has(name) && shown.length === 1}
            onchange={(event) => toggleColumn(name, event.currentTarget.checked)}>{name}</label>
        {/each}
      </details>
      <button class="secondary" disabled={busy} onclick={() => load()}>{page ? '重新查询' : '浏览表数据'}</button>
      {#if page}<button class="secondary" disabled={busy} onclick={() => onExport?.({
        schema:object.schema, table:object.object, offset, sort, descending, filterColumn, filter
      })}>导出 XLSX</button>{/if}
      {#if page?.editable}<button type="button" onclick={() => edit('insert')}>新增行</button>{/if}
    </div>
  </div>
  {#if message}<p role="alert">{message}</p>{/if}
  {#if busy}<p role="status">正在加载…</p>{/if}
  {#if page}
    <div class="row-actions">
      <label>筛选字段<select bind:value={filterColumn}><option value="">全部</option>{#each page.columns as [name]}<option value={name}>{name}</option>{/each}</select></label>
      <label>包含文字<input bind:value={filter}></label>
      <label>排序字段<select bind:value={sort}><option value="">默认</option>{#each page.columns as [name]}<option value={name}>{name}</option>{/each}</select></label>
      <label>倒序<input type="checkbox" bind:checked={descending}></label>
    </div>
    <div class="table-scroll">
      <table aria-label="表行" class:grid-compact={density === 'compact'} class:grid-freeze-first={freeze}><thead><tr>{#each shown as [name]}<th scope="col">{name}</th>{/each}{#if page.editable}<th>操作</th>{/if}</tr></thead>
        <tbody>{#each page.items as item}{@const row = cells(item)}
          <tr>{#each shown as [name]}<td class="table-data-cell" title={display(row[name])}>{display(row[name])}</td>{/each}{#if page.editable}
          <td><div class="row-actions"><button class="secondary" onclick={() => edit('update',item)}>改行</button>
          <button class="secondary destructive" onclick={() => edit('delete',item)}>删行</button></div></td>{/if}</tr>
        {:else}<tr><td colspan={shown.length + Number(page.editable)}>暂无数据</td></tr>{/each}</tbody>
      </table>
    </div>
    <div class="row-actions">
      <label class="result-freeze">每页行数
        <select aria-label="表数据每页行数" value={pageSize} onchange={changePageSize}>
          {#each GRID_PAGE_SIZES as size (size.value)}<option value={size.value}>{size.label}</option>{/each}
        </select>
      </label>
      <button class="secondary" disabled={busy || !offset} onclick={() => load(Math.max(0, offset-pageSize))}>上一页</button>
      <button class="secondary" disabled={busy || page.next_offset === null} onclick={() => load(page.next_offset)}>下一页</button>
    </div>
  {/if}
</section>

{#if editor}
  <Modal title={{insert:'新增行',update:'修改行',delete:'删除行'}[editor.action]} wide {close}>
    <form onsubmit={save}>
      {#if editor.original}<div class="full-field"><p>原始行</p><pre>{editor.original}</pre></div>{/if}
      {#if editor.action !== 'delete'}
        <label class="full-field">{editor.action === 'insert' ? '新行 JSON' : '待修改字段 JSON'}
          <textarea rows="4" bind:value={editor.values} oninput={() => {preview='';}} required></textarea>
        </label>
      {/if}
      {#if preview}<pre class="full-field">{preview}</pre>{/if}
      {#if error}<p role="alert">{error}</p>{/if}
      <div class="row-actions"><button class="secondary" type="button" disabled={busy} onclick={close}>取消</button>
        <button disabled={busy}>{preview ? '确认执行' : '预览 SQL'}</button></div>
    </form>
  </Modal>
{/if}
