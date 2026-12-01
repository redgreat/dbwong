<script>
  import { onMount } from 'svelte';
  import { api } from '../shared/api.js';
  import { downloadExcel } from './excelFile.js';
  import Modal from '../shared/components/Modal.svelte';
  import './excel.css';

  let {
    connection, mode, schema = '', table = '', columns = [], types = [],
    sql = '', offset = 0, sort = null, descending = false,
    filterColumn = null, filter = '', report, onClose
  } = $props();
  let allColumns = $state([]);
  let allTypes = $state([]);
  let selected = $state([]);
  let header = $state(true);
  let scope = $state('page');
  let sheet = $state(table || '查询结果');
  let busy = $state(false);
  let message = $state('');

  onMount(async () => {
    if (mode === 'table') {
      try {
        const result = await api('/api/connections/metadata', {
          kind: 'columns', connection: connection.id, schema, object: table
        });
        allColumns = result.rows.map((row) => row[0]);
        allTypes = result.rows.map((row) => row[1]);
      } catch (error) {
        message = error.message;
        return;
      }
    } else {
      allColumns = columns;
      allTypes = types;
    }
    selected = allColumns.map((_, index) => index);
  });

  function toggleAll() {
    selected = selected.length === allColumns.length ? [] : allColumns.map((_, index) => index);
  }

  async function run() {
    if (busy || !selected.length) return;
    busy = true;
    message = '';
    try {
      const body = mode === 'table'
        ? {
            mode: 'table', connection: connection.id, schema, table,
            columns: selected.map((index) => allColumns[index]).filter(Boolean),
            header, scope, offset: Number(offset) || 0, sort, descending,
            filter_column: filterColumn || null, filter, sheet
          }
        : {mode: 'query', connection: connection.id, sql, header, scope, sheet};
      const name = (sheet || 'export').replace(/[\\/:*?"<>|]+/g, '_') + '.xlsx';
      const result = await downloadExcel('/api/connections/excel/export', body, name);
      report(`已导出 ${result.rows} 行${result.truncated ? '（结果已截断，请缩小范围）' : ''}。`);
    } catch (error) {
      message = error.message;
    } finally {
      busy = false;
    }
  }
</script>

<Modal title={mode === 'table' ? '导出表为 Excel' : '导出查询结果为 Excel'} wide close={onClose}>
  <div class="excel-grid">
    <label>工作表名<input bind:value={sheet} maxlength="31"></label>
    <label>包含表头<input type="checkbox" bind:checked={header}></label>
    <label>范围
      <select bind:value={scope}>
        <option value="page">当前页</option>
        <option value="all">完整筛选结果（最多 100000 行）</option>
      </select>
    </label>
  </div>
  <div class="excel-columns">
    <div class="row-actions">
      <strong>选择列</strong>
      <button class="secondary" type="button" disabled={!allColumns.length} onclick={toggleAll}>
        {selected.length === allColumns.length ? '全不选' : '全选'}
      </button>
    </div>
    <div class="table-scroll">
      <table aria-label="导出列">
        <thead><tr><th>列</th><th>类型</th></tr></thead>
        <tbody>
          {#each allColumns as name, index}
            <tr><td><label><input type="checkbox" bind:group={selected} value={index}>{name}</label></td>
              <td>{allTypes[index] || ''}</td></tr>
          {:else}<tr><td colspan="2">暂无可导出的列</td></tr>{/each}
        </tbody>
      </table>
    </div>
  </div>
  {#if message}<p role="alert">{message}</p>{/if}
  <div class="row-actions">
    <button disabled={busy || !selected.length} onclick={run}>导出 XLSX</button>
    <button class="secondary" type="button" disabled={busy} onclick={onClose}>关闭</button>
  </div>
</Modal>
