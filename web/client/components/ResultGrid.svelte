<script>
  import { loadColumnSort, loadColumnWidths, loadFreezeFirstColumn, loadHiddenColumns, loadResultFilters, loadTypeColors, saveColumnSort, saveColumnWidths, saveFreezeFirstColumn, saveHiddenColumns, saveResultFilters, saveTypeColors } from '../gridDensity.js';
  import Modal from '../../shared/components/Modal.svelte';

  let { result, density = 'standard', username = '' } = $props();
  const storedFilters = loadResultFilters(username);
  let copied = $state(false);
  let copiedColumns = $state(false);
  let search = $state(storedFilters.search);
  let sortColumn = $state(-1);
  let ascending = $state(true);
  let hidden = $state(new Set(loadHiddenColumns(username)));
  let filters = $state(storedFilters.filters);
  let widths = $state(loadColumnWidths(username));
  let freeze = $state(loadFreezeFirstColumn(username));
  let typeColors = $state(loadTypeColors(username));
  let cellDetail = $state(null);
  // 搜索词与按列筛选按账号记忆，换结果后保持。
  $effect(() => {
    void search;
    void filters;
    saveResultFilters(username, { search, filters });
  });
  function toggleFreeze(event) {
    freeze = event.currentTarget.checked;
    saveFreezeFirstColumn(username, freeze);
  }
  function toggleTypeColors(event) {
    typeColors = event.currentTarget.checked;
    saveTypeColors(username, typeColors);
  }
  // 仅用于配色，按列的数据类型归为数值/文本/时间/布尔/二进制。
  const typeKind = (type) => {
    const base = String(type ?? '').toLowerCase();
    if (/(int|serial|decimal|numeric|float|double|real|money|number)/.test(base)) return 'type-numeric';
    if (/(date|time|timestamp)/.test(base)) return 'type-temporal';
    if (/(bool|bit\b)/.test(base)) return 'type-boolean';
    if (/(bytea|blob|binary|varbinary|image)/.test(base)) return 'type-binary';
    return 'type-string';
  };
  const formatCell = (value) => {
    const text = value ?? '';
    try {
      return JSON.stringify(JSON.parse(text), null, 2);
    } catch {
      return text;
    }
  };
  let resize = $state(null);
  const columns = $derived((result?.columns ?? []).flatMap((name,index) => hidden.has(name) ? [] : [{name,index}]));
  const columnStyle = (index) => {
    const width = widths[result?.columns?.[index]];
    return width ? `width:${width}` : undefined;
  };
  function startResize(event, index) {
    const cell = event.currentTarget.closest('th');
    if (!cell) return;
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = cell.offsetWidth;
    const move = (moveEvent) => {
      const width = Math.max(60, startWidth + moveEvent.clientX - startX);
      widths = { ...widths, [result.columns[index]]: `${width}px` };
    };
    const finish = () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', finish);
      saveColumnWidths(username, widths);
      resize = null;
    };
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', finish);
    resize = index;
  }
  function resetWidths() {
    widths = {};
    saveColumnWidths(username, widths);
  }
  function toggleColumn(index) {
    const name = result.columns[index];
    const next = new Set(hidden);
    if (next.has(name)) next.delete(name);
    else next.add(name);
    hidden = next;
    saveHiddenColumns(username, [...next]);
    if (sortColumn >= 0 && next.has(result.columns[sortColumn])) sortColumn = -1;
    copied = false;
  }
  const visible = $derived.by(() => {
    const term = search.trim().toLowerCase();
    const rows = (result?.rows ?? []).filter((row) => {
      if (term && !columns.some(({index}) => String(row[index] ?? 'NULL').toLowerCase().includes(term))) {
        return false;
      }
      return columns.every(({name, index}) => {
        const filter = (filters[name] ?? '').trim().toLowerCase();
        return !filter || String(row[index] ?? 'NULL').toLowerCase().includes(filter);
      });
    });
    if (sortColumn < 0) return rows;
    return rows.sort((a,b) => {
      if (a[sortColumn] == null) return b[sortColumn] == null ? 0 : 1;
      if (b[sortColumn] == null) return -1;
      return String(a[sortColumn]).localeCompare(String(b[sortColumn]), undefined, {numeric:true}) * (ascending ? 1 : -1);
    });
  });
  function sort(index) {
    ascending = sortColumn === index ? !ascending : true;
    sortColumn = index;
    saveColumnSort(username, { column: result.columns[index], ascending });
    copied = false;
  }
  // 换结果时恢复该账号上次记住的排序列。
  $effect(() => {
    const columns = result?.columns ?? [];
    void username;
    const saved = loadColumnSort(username);
    if (saved && columns.includes(saved.column)) {
      sortColumn = columns.indexOf(saved.column);
      ascending = saved.ascending;
    }
  });
  function resetView() {
    hidden = new Set();
    saveHiddenColumns(username, []);
    filters = {};
    sortColumn = -1;
    saveColumnSort(username, null);
    search = '';
    copied = false;
  }
  async function copyColumns() {
    try {
      await navigator.clipboard.writeText(columns.map(({name}) => name).join('\t'));
      copiedColumns = true;
    } catch {
      copiedColumns = false;
    }
  }
  // 仅导出当前视图（应用了筛选与排序后的可见行），带 BOM 便于 Excel 打开。
  function exportCsv() {
    const escape = (value) => {
      const text = value === null || value === undefined ? '' : String(value);
      return /[",\n\r]/.test(text) ? '"' + text.replaceAll('"', '""') + '"' : text;
    };
    const header = columns.map(({name}) => escape(name)).join(',');
    const body = visible.map((row) => columns.map(({index}) => escape(row[index])).join(','));
    const blob = new Blob(['﻿' + header + '\n' + body.join('\n')], {type: 'text/csv;charset=utf-8'});
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = 'dbwong-result-' + new Date().toISOString().slice(0, 19).replaceAll(':', '-') + '.csv';
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
  async function copy() {
    const escape = value => String(value ?? 'NULL').replaceAll('\t', ' ').replaceAll('\r', ' ').replaceAll('\n', ' ');
    const lines = [result.columns, ...visible].map(row => columns.map(({index}) => escape(row[index])).join('\t'));
    try {
      await navigator.clipboard.writeText(lines.join('\n'));
      copied = true;
    } catch { copied = false; }
  }
</script>

{#if result}
  <div class="panel-heading">
    <p role="status">{result.affected === null || result.affected === undefined ? "返回 " + result.rows.length + " 行" : "影响 " + result.affected + " 行"}{result.truncated ? '，结果已截断' : ''}
      {result.elapsed_ms !== undefined ? ' · ' + result.elapsed_ms + ' ms' : ''}
      {result.request ? ' · ' + result.request : ''}</p>
    {#if result.columns.length}<div class="row-actions result-tools">
      <input aria-label="筛选结果预览" placeholder="筛选结果预览" bind:value={search} oninput={() => { copied = false; }}>
      <details class="result-columns"><summary>显示列</summary>
        {#each result.columns as name,index}
          <label><input type="checkbox" checked={!hidden.has(name)} disabled={!hidden.has(name) && columns.length === 1}
            onchange={() => toggleColumn(index)}>{name || '列 ' + (index + 1)}</label>
        {/each}
      </details>
      <details class="result-column-filters"><summary>按列筛选</summary>
        {#each columns as {name,index} (name)}
          <input aria-label={'筛选列 ' + (name || ('列 ' + (index + 1)))} placeholder={name || '列 ' + (index + 1)}
            value={filters[name] ?? ''}
            oninput={(event) => { filters = { ...filters, [name]: event.currentTarget.value }; copied = false; }}>
        {/each}
      </details>
      {#if search || hidden.size || sortColumn >= 0 || Object.keys(filters).length}
        <button class="secondary" onclick={resetView}>重置视图</button>
      {/if}
      <label class="result-freeze"><input type="checkbox" checked={freeze} onchange={toggleFreeze}>冻结首列</label>
      <label class="result-freeze"><input type="checkbox" checked={typeColors} onchange={toggleTypeColors}>类型配色</label>
      <button class="secondary" type="button" onclick={resetWidths}>重置列宽</button>
      <button class="secondary" onclick={copy}>{copied ? '已复制' : '复制当前结果'}</button>
      <button class="secondary" type="button" onclick={copyColumns}>{copiedColumns ? '已复制' : '复制列名'}</button>
      <button class="secondary" type="button" onclick={exportCsv}>导出 CSV</button>
    </div>{/if}
  </div>
  {#if result.columns.length}
    {#if search.trim() || Object.keys(filters).length}<p>显示 {visible.length} / {result.rows.length} 行预览</p>{/if}
    <div class="table-scroll">
      <table aria-label="查询结果" class:grid-compact={density === 'compact'} class:grid-freeze-first={freeze} class:type-colors={typeColors}>
        <thead><tr><th class="result-rownum" scope="col" aria-label="行号">#</th>{#each columns as {name:heading,index} (index)}<th scope="col" title={result.types?.[index]} style={columnStyle(index)}
            aria-sort={index === sortColumn ? (ascending ? 'ascending' : 'descending') : undefined}>
          <button class="secondary result-sort" onclick={() => sort(index)}>{heading}{index === sortColumn ? (ascending ? ' ↑' : ' ↓') : ''}</button>
          <span class="result-resizer" role="separator" aria-orientation="vertical" title="拖拽调整列宽"
            class:active={resize === index} onmousedown={(event) => startResize(event, index)}></span>
        </th>{/each}</tr></thead>
        <tbody>{#each visible as row, rowIndex}<tr><td class="result-rownum">{rowIndex + 1}</td>{#each columns as {index} (index)}<td
            class={row[index] === null ? 'type-null' : typeKind(result.types?.[index])}
            title="双击查看完整内容" ondblclick={() => { cellDetail = { value: row[index] }; }}>{row[index] ?? 'NULL'}</td>{/each}</tr>{/each}</tbody>
      </table>
    {#if !result.rows.length && result.affected === null}
      <p class="result-empty">查询成功，返回 0 行。</p>
    {/if}
    </div>
  {/if}
{/if}

{#if cellDetail}
  <Modal title="单元格内容" wide close={() => { cellDetail = null; }}>
    <pre class="cell-detail">{formatCell(cellDetail.value)}</pre>
    <div class="row-actions">
      <button class="secondary" type="button"
        onclick={() => { void navigator.clipboard.writeText(formatCell(cellDetail.value)); }}>复制</button>
      <button class="secondary" type="button" onclick={() => { cellDetail = null; }}>关闭</button>
    </div>
  </Modal>
{/if}
