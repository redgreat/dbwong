<script>
  import { api } from '../../shared/api.js';
  import { GRID_PAGE_SIZES, loadFreezeFirstColumn, loadPageSize, loadTableColumns, saveFreezeFirstColumn, savePageSize, saveTableColumns } from '../gridDensity.js';
  import Modal from '../../shared/components/Modal.svelte';
  import { referenceQuery, rowStatement, sqlLiteral } from '../rowStatements.js';
  import RowInspector from './RowInspector.svelte';
  import { onMount } from 'svelte';

  let { connection, object, onExport, onReference, density = 'standard', username = '' } = $props();
  let foreignKeys = $state([]);
  let inspectIndex = $state(null);
  onMount(() => {
    api('/api/connections/metadata', {kind:'foreign_keys', connection:connection.id, schema:object.schema, object:object.object})
      .then((response) => { foreignKeys = response.rows; })
      .catch(() => { foreignKeys = []; });
  });
  // 检查器只列出单列外键，且该列在当前行有值。
  const references = $derived.by(() => {
    if (inspectIndex === null || !page?.items[inspectIndex]) return [];
    const row = cells(page.items[inspectIndex]);
    const groups = new Map();
    for (const [name, column, refSchema, refTable, refColumn] of foreignKeys) {
      groups.set(name, [...(groups.get(name) ?? []), {column, refSchema, refTable, refColumn}]);
    }
    return [...groups].flatMap(([name, parts]) => parts.length === 1 && row[parts[0].column] != null
      ? [{key:name, ...parts[0], value:row[parts[0].column]}] : []);
  });
  function moveInspect(delta) {
    inspectIndex = Math.min(page.items.length - 1, Math.max(0, (inspectIndex ?? 0) + delta));
  }
  function openReference(reference) {
    onReference?.(referenceQuery(connection.engine, reference.refSchema, reference.refTable, reference.refColumn, reference.value));
  }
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
  // 单元格级批量编辑：双击进入编辑，统一提交为一次 patch。
  let edits = $state({});
  let editing = $state(null);
  const pendingEdits = $derived(
    Object.values(edits).reduce((total, row) => total + Object.keys(row).length, 0),
  );
  function startCellEdit(rowIndex, name, current) {
    edits = {
      ...edits,
      [rowIndex]: { ...(edits[rowIndex] ?? {}), [name]: current },
    };
    editing = { rowIndex, name };
  }
  function setCellEdit(rowIndex, name, value) {
    edits = {
      ...edits,
      [rowIndex]: { ...(edits[rowIndex] ?? {}), [name]: value },
    };
  }
  const isEditing = (rowIndex, name) =>
    editing?.rowIndex === rowIndex && editing.name === name;

  async function saveEdits() {
    if (busy || !pendingEdits) return;
    const changes = [];
    for (const [rowIndex, row] of Object.entries(edits)) {
      const original = page.items[Number(rowIndex)];
      if (!original) continue;
      for (const [column, value] of Object.entries(row)) {
        changes.push({ original, column, value });
      }
    }
    busy = true;
    try {
      const result = await request('patch', { changes });
      message = `已更新 ${result.data.changed} 个单元格。`;
      edits = {};
      editing = null;
      busy = false;
      await load(offset);
    } catch (failure) {
      message = failure.status === 409 ? '记录已变化，请刷新后重试。' : failure.message;
    } finally {
      busy = false;
    }
  }

  function cells(row) {
    return JSON.parse(row, (_key, value, context) =>
      typeof value === 'number' && context?.source ? context.source : value);
  }

  function display(value) {
    if (value === null || value === undefined) return 'NULL';
    return typeof value === 'object' ? JSON.stringify(value) : String(value);
  }

  const hasKey = $derived((page?.columns ?? []).some(([, , key]) => key));
  // 复制为语句只读取当前页行数据，不执行，也不改变草稿。
  async function copyRowSql(item, action) {
    const sql = rowStatement(connection.engine, object.schema, object.object, page.columns, cells(item), action);
    if (!sql) {
      message = action === 'insert' ? '当前表没有可写字段。' : '该表没有主键，无法生成 UPDATE 或 DELETE。';
      return;
    }
    try {
      await navigator.clipboard.writeText(sql);
      message = '已复制 ' + action.toUpperCase() + ' 语句。';
    } catch { message = '无法写入剪贴板。'; }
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
      inspectIndex = null;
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
      {#if page?.editable}<button class="secondary" type="button" disabled={busy || !pendingEdits}
        onclick={saveEdits}>保存单元格修改（{pendingEdits}）</button>{/if}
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
    {#if inspectIndex !== null && page.items[inspectIndex]}
      <RowInspector columns={page.columns.map(([name]) => ({name, index:name}))} row={cells(page.items[inspectIndex])}
        position={inspectIndex + 1} total={page.items.length} onMove={moveInspect} onClose={() => { inspectIndex = null; }} />
      {#if references.length}
        <div class="row-inspector row-inspector-refs" aria-label="外键引用">
          <strong>引用（打开为查询草稿，不自动执行）</strong>
          {#each references as reference (reference.key)}
            <button class="secondary" type="button" onclick={() => openReference(reference)}>
              {reference.column} → {reference.refSchema}.{reference.refTable}.{reference.refColumn} = {sqlLiteral(connection.engine, reference.value)}
            </button>
          {/each}
        </div>
      {/if}
    {/if}
    <div class="table-scroll">
      <table aria-label="表行" class:grid-compact={density === 'compact'} class:grid-freeze-first={freeze}><thead><tr>{#each shown as [name]}<th scope="col">{name}</th>{/each}<th>复制 SQL</th>{#if page.editable}<th>操作</th>{/if}</tr></thead>
        <tbody>{#each page.items as item, rowIndex}{@const row = cells(item)}
          <tr>{#each shown as [name]}<td class="table-data-cell"
              class:cell-editing={page.editable && isEditing(rowIndex, name)}
              title={page.editable ? '双击编辑单元格' : display(row[name])}
              ondblclick={() => { if (page.editable) startCellEdit(rowIndex, name, display(row[name])); }}>
              {#if page.editable && isEditing(rowIndex, name)}
                <input class="cell-input" aria-label={'编辑 ' + name} value={edits[rowIndex]?.[name] ?? ''}
                  oninput={(event) => setCellEdit(rowIndex, name, event.currentTarget.value)}
                  onchange={(event) => setCellEdit(rowIndex, name, event.currentTarget.value)}
                  onkeydown={(event) => {
                    if (event.key === 'Enter') { setCellEdit(rowIndex, name, event.currentTarget.value); editing = null; }
                    if (event.key === 'Escape') { editing = null; }
                  }}
                  onblur={(event) => { if (editing?.rowIndex === rowIndex && editing.name === name) setCellEdit(rowIndex, name, event.currentTarget.value); }}>
              {:else if edits[rowIndex]?.[name] !== undefined}
                <span class="cell-dirty">{display(edits[rowIndex][name])}</span>
              {:else}{display(row[name])}{/if}</td>{/each}
          <td><div class="row-actions">
            <button class="secondary" type="button" aria-pressed={inspectIndex === rowIndex} onclick={() => { inspectIndex = inspectIndex === rowIndex ? null : rowIndex; }}>详情</button>
            <button class="secondary" type="button" onclick={() => copyRowSql(item, 'insert')}>INSERT</button>
            <button class="secondary" type="button" disabled={!hasKey} onclick={() => copyRowSql(item, 'update')}>UPDATE</button>
            <button class="secondary" type="button" disabled={!hasKey} onclick={() => copyRowSql(item, 'delete')}>DELETE</button>
          </div></td>{#if page.editable}
          <td><div class="row-actions"><button class="secondary" onclick={() => edit('update',item)}>改行</button>
          <button class="secondary destructive" onclick={() => edit('delete',item)}>删行</button></div></td>{/if}</tr>
        {:else}<tr><td colspan={shown.length + 1 + Number(page.editable)}>暂无数据</td></tr>{/each}</tbody>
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
