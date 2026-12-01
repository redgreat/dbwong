<script>
  import { onMount } from 'svelte';
  import { api } from '../shared/api.js';
  import { uploadExcel } from './excelFile.js';
  import Modal from '../shared/components/Modal.svelte';
  import './excel.css';

  let { connection, schema = '', table = '', report, onClose } = $props();
  let file = $state(null);
  let sheets = $state([]);
  let sheet = $state('');
  let headerRow = $state(1);
  let columns = $state([]);
  let sample = $state([]);
  let total = $state(0);
  let truncated = $state(false);
  let targets = $state([]);
  let mapping = $state([]);
  let emptyAsNull = $state(true);
  let applyValue = $state('1');
  let busy = $state(false);
  let message = $state('');
  let errors = $state([]);
  let done = $state(null);

  const required = (target) => target.nullable === false;

  async function loadTargets() {
    if (!schema || !table) { targets = []; return []; }
    try {
      const result = await api('/api/connections/metadata', {
        kind: 'columns', connection: connection.id, schema, object: table
      });
      targets = result.rows.map((row) => ({
        name: row[0], type: row[1],
        nullable: row[2] === 'YES' || row[2] === 'true',
        key: row[3] === 'true' || row[3] === true
      }));
    } catch (error) {
      targets = [];
      message = error.message;
    }
    return targets;
  }

  onMount(() => { void loadTargets(); });

  function autoMap(list) {
    mapping = columns.map((name) => {
      const found = list.find((target) => target.name.toLowerCase() === String(name).toLowerCase());
      return found ? found.name : '';
    });
  }

  async function preview() {
    if (!file || busy) return;
    busy = true;
    message = '';
    errors = [];
    done = null;
    try {
      const form = new FormData();
      form.append('file', file);
      form.append('connection', connection.id);
      form.append('sheet', sheet);
      form.append('header_row', String(headerRow));
      form.append('limit', '20');
      const result = await uploadExcel('/api/connections/excel/preview', form);
      sheets = result.sheets;
      sheet = result.sheet;
      columns = result.columns;
      sample = result.sample_rows;
      total = result.total_rows;
      truncated = result.truncated;
      autoMap(targets);
    } catch (error) {
      message = error.message;
    } finally {
      busy = false;
    }
  }

  function pick(event) {
    file = event.target.files?.[0] ?? null;
    if (file) void preview();
  }

  function reloadTargets() {
    void loadTargets().then((list) => autoMap(list));
  }

  async function submit() {
    if (busy || !file) return;
    const chosen = mapping.map((target, index) => ({column: index, target}))
      .filter((item) => item.target);
    if (!schema.trim() || !table.trim() || !chosen.length) {
      message = '请填写目标表并至少映射一个字段。';
      return;
    }
    busy = true;
    message = '';
    errors = [];
    done = null;
    try {
      const form = new FormData();
      form.append('file', file);
      form.append('connection', connection.id);
      form.append('schema', schema.trim());
      form.append('table', table.trim());
      form.append('sheet', sheet);
      form.append('header_row', String(headerRow));
      form.append('empty_as_null', emptyAsNull ? '1' : '0');
      form.append('apply', applyValue);
      form.append('mapping', JSON.stringify(chosen));
      const result = await uploadExcel('/api/connections/excel/import', form);
      if (result.ok) {
        done = result;
        report(`已导入 ${result.inserted} 行。`);
      } else {
        errors = result.errors;
        report('导入未提交，请修正表格中的错误。', true);
      }
    } catch (error) {
      message = error.message;
    } finally {
      busy = false;
    }
  }
</script>

<Modal title="导入 Excel" wide close={onClose}>
  <form class="excel-form" onsubmit={(event) => event.preventDefault()}>
    <label class="excel-file">选择 XLSX 文件
      <input type="file" accept=".xlsx,.xlsm,.xls" disabled={busy} onchange={pick}>
    </label>
    <div class="excel-grid">
      <label>工作表
        <select bind:value={sheet} disabled={busy || !sheets.length} onchange={preview}>
          {#each sheets as name}<option value={name}>{name}</option>{/each}
        </select>
      </label>
      <label>表头行<input type="number" min="1" bind:value={headerRow} disabled={busy}
        onchange={preview}></label>
      <label>空单元格视为 NULL<input type="checkbox" bind:checked={emptyAsNull}></label>
    </div>
    {#if message}<p role="alert">{message}</p>{/if}
    {#if total || truncated}
      <p role="status">数据 {total} 行{truncated ? '（预览仅显示前 20 行）' : ''}</p>
    {:else if columns.length === 0 && file}
      <p role="status">工作表为空或所选表头行无效。</p>
    {/if}
  </form>

  {#if columns.length}
    <form class="excel-form" onsubmit={(event) => event.preventDefault()}>
      <div class="excel-target">
        <label>目标 schema<input value={schema} onchange={reloadTargets} disabled={busy}></label>
        <label>目标表<input value={table} onchange={reloadTargets} disabled={busy}></label>
        <button class="secondary" type="button" disabled={busy} onclick={reloadTargets}>重新读取字段</button>
      </div>
      <div class="table-scroll excel-mapping">
        <table aria-label="字段映射">
          <thead><tr><th>工作表列</th><th>示例</th><th>目标字段</th></tr></thead>
          <tbody>
            {#each columns as name, index}
              {@const values = sample.map((row) => row[index]).filter((value) => value !== null && value !== undefined)}
              <tr class:excel-unmapped={!mapping[index]}>
                <td>{name}</td>
                <td class="excel-sample" title={values.join(' / ')}>{values.slice(0, 3).join(' / ') || '空'}</td>
                <td>
                  <select bind:value={mapping[index]} disabled={busy || !targets.length}>
                    <option value="">不导入</option>
                    {#each targets as target}
                      <option value={target.name}>{target.name}{required(target) ? ' *' : ''} · {target.type}</option>
                    {/each}
                  </select>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <p class="excel-hint">带 * 的目标字段为必填（非空且无默认值），必须映射。</p>
      {#if errors.length}
        <div class="table-scroll excel-errors">
          <table aria-label="导入错误">
            <thead><tr><th>工作表行</th><th>字段</th><th>错误</th></tr></thead>
            <tbody>
              {#each errors as item}
                <tr><td>{item.row || '—'}</td><td>{item.column || '—'}</td><td>{item.message}</td></tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
      {#if done}
        <p role="status">已导入 {done.inserted} 行，请求号 {done.request}。</p>
      {/if}
      <div class="row-actions">
        <button class="secondary" type="button" disabled={busy}
          onclick={() => { applyValue = '0'; submit(); }}>预览校验</button>
        <button disabled={busy} onclick={() => { applyValue = '1'; submit(); }}>提交导入</button>
        <button class="secondary" type="button" disabled={busy} onclick={onClose}>关闭</button>
      </div>
    </form>
  {/if}
</Modal>
