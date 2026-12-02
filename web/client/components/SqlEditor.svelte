<script>
  import { onMount } from 'svelte';
  import { basicSetup } from 'codemirror';
  import { EditorState } from '@codemirror/state';
  import { EditorView, keymap } from '@codemirror/view';
  import { sql, PostgreSQL, MySQL, MSSQL } from '@codemirror/lang-sql';
  import { gotoLine, openSearchPanel } from '@codemirror/search';
  import { format } from 'sql-formatter';
  import { downloadSql } from '../sqlFile.js';
  import Modal from '../../shared/components/Modal.svelte';

  let { engine, draft, onDraft, run, explain, script, disabled, schema, objects, report } = $props();
  let paramOpen = $state(false);
  let detected = $state([]);
  let paramValues = $state({});
  let snippetOpen = $state(false);

  // 常用 SQL 片段：{table} 会替换为当前对象的表名（未选中对象时保留占位符）。
  const SNIPPET_GROUPS = [
    {label:'查询',items:[
      {label:'SELECT 取样 100 行',text:'SELECT *\nFROM {table}\nLIMIT 100;'},
      {label:'统计行数',text:'SELECT COUNT(*) AS total\nFROM {table};'},
      {label:'去重取值',text:'SELECT DISTINCT {column}\nFROM {table}\nORDER BY 1\nLIMIT 100;'},
      {label:'近 7 天数据',text:"-- 近 7 天\nWHERE created_at >= now() - interval '7 days'"},
      {label:'左连接',text:'SELECT a.*, b.name\nFROM {table} a\nLEFT JOIN other_table b ON b.id = a.other_id\nLIMIT 100;'}
    ]},
    {label:'变更',items:[
      {label:'新增行',text:"INSERT INTO {table} (col1, col2)\nVALUES ('a', 'b');"},
      {label:'更新行',text:"UPDATE {table}\nSET col1 = 'x'\nWHERE id = 1;"},
      {label:'删除行',text:'DELETE FROM {table}\nWHERE id = 1;'}
    ]},
    {label:'结构',items:[
      {label:'建表',text:'CREATE TABLE {table} (\n  id integer PRIMARY KEY,\n  name text\n);'},
      {label:'加字段',text:'ALTER TABLE {table}\n  ADD COLUMN note text;'},
      {label:'建索引',text:'CREATE INDEX idx_{table}_note ON {table} (note);'}
    ]},
    {label:'事务',items:[
      {label:'开始并提交',text:'BEGIN;\n\nCOMMIT;'},
      {label:'回滚',text:'ROLLBACK;'}
    ]}
  ];

  function insertSnippet(text) {
    if (!editor) return;
    const table = Object.keys(objects ?? {})[0];
    editor.dispatch(editor.state.replaceSelection(table ? text.replaceAll('{table}', table) : text));
    snippetOpen = false;
  }

  // 识别 $N、:name、@name 与 ? 占位符，用于在浏览器内填值后替换到草稿。
  function parsePlaceholders(sql) {
    const found = [];
    const seen = new Set();
    const pattern = /(?<!:):([A-Za-z_][A-Za-z0-9_]*)|@([A-Za-z_][A-Za-z0-9_]*)|\$(\d+)|\?/g;
    let match;
    let ordinal = 0;
    while ((match = pattern.exec(sql))) {
      const token = match[0];
      const key = token === '?' ? `?${ordinal++}` : token;
      if (seen.has(key)) continue;
      seen.add(key);
      found.push({ token, key, kind: token === '?' || match[3] ? 'positional' : 'named' });
    }
    return found;
  }

  function literalOf(value) {
    const text = String(value).trim();
    if (/^-?\d+(\.\d+)?$/.test(text)) return text;
    return "'" + text.replaceAll("'", "''") + "'";
  }

  function openParams() {
    detected = parsePlaceholders(editor.state.doc.toString());
    paramValues = {};
    paramOpen = true;
  }

  function applyParams() {
    let text = editor.state.doc.toString();
    for (const item of detected) {
      const value = paramValues[item.key];
      if (value === undefined || value === '') continue;
      const literal = literalOf(value);
      if (item.token === '?') {
        text = text.replace('?', literal);
      } else {
        const escaped = item.token.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
        text = text.replace(new RegExp(escaped, 'g'), () => literal);
      }
    }
    replace(text);
    paramOpen = false;
  }
  const dialects = { postgres: PostgreSQL, mysql: MySQL, mssql: MSSQL };
  const formatDialects = { postgres: 'postgresql', mysql: 'mysql', mssql: 'transactsql' };
  let host;
  let editor;
  let opening = false;
  let selectionLength = $state(0);
  function updateSelection(state) {
    const {from,to} = state.selection.main;
    selectionLength = state.sliceDoc(from,to).trim().length;
  }

  function saveDraft() {
    downloadSql(editor.state.doc.toString(), '查询草稿.sql');
  }

  function runSelection(action = run, onlySelected = false) {
    if (disabled) return;
    const selected = editor.state.sliceDoc(editor.state.selection.main.from, editor.state.selection.main.to);
    if (onlySelected && !selected.trim()) return;
    void action(selected.trim() || editor.state.doc.toString());
  }

  function replace(text) {
    editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: text } });
  }

  function formatDraft() {
    try { replace(format(editor.state.doc.toString(), { language: formatDialects[engine] })); }
    catch { report('格式化失败，草稿已保留。'); }
  }

  async function openFile(event) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = '';
    if (!file || opening) return;
    if (file.size > 65536) { report('SQL 文件不能超过 64 KiB。'); return; }
    opening = true;
    try {
      const text = await file.text();
      if (editor) replace(text);
    } catch { report('读取 SQL 文件失败。'); }
    finally { opening = false; }
  }

  onMount(() => {
    editor = new EditorView({
      state: EditorState.create({
        doc: draft,
        extensions: [
          basicSetup,
          sql({ dialect: dialects[engine], schema: schema ? { [schema]: objects } : undefined }),
          keymap.of([{ key: 'Mod-Enter', run: () => { runSelection(); return true; } }]),
          EditorView.contentAttributes.of({ 'aria-label': 'SQL 编辑器' }),
          EditorView.updateListener.of(update => {
            if (update.docChanged) onDraft(update.state.doc.toString());
            if (update.selectionSet || update.docChanged) updateSelection(update.state);
          })
        ]
      }),
      parent: host
    });
    return () => { editor.destroy(); editor = undefined; };
  });
</script>

<div class="row-actions editor-toolbar">
  <button type="button" {disabled} onclick={() => runSelection()}>执行查询</button>
  <button class="secondary" type="button" disabled={disabled || !selectionLength} onclick={() => runSelection(run,true)}>执行选区</button>
  {#if script}<button class="secondary" type="button" {disabled} onclick={() => script(editor.state.doc.toString())}>执行脚本</button>{/if}
  {#if explain}<button class="secondary" type="button" {disabled} onclick={() => runSelection(explain)}>执行计划</button>{/if}
  <button class="secondary" type="button" onclick={() => openSearchPanel(editor)}>查找替换</button>
  <button class="secondary" type="button" onclick={() => gotoLine(editor)}>跳转行号</button>
  <button class="secondary" type="button" onclick={openParams}>参数</button>
  <button class="secondary" type="button" onclick={() => { snippetOpen = true; }}>片段</button>
  <button class="secondary" type="button" onclick={formatDraft}>格式化</button>
  <button class="secondary" type="button" disabled={!draft} onclick={saveDraft}>保存 SQL 文件</button>
  <label class="secondary sql-file">打开 SQL 文件<input type="file" accept=".sql,text/plain" onchange={openFile}></label>
</div>
<div class="sql-editor" bind:this={host}></div>

{#if paramOpen}
  <Modal title="SQL 参数" close={() => { paramOpen = false; }}>
    {#if detected.length}
      <p class="param-hint">为占位符填值后会替换到当前草稿。</p>
      {#each detected as item (item.key)}
        <label>{item.token}<input bind:value={paramValues[item.key]} placeholder="值" maxlength="200"></label>
      {/each}
      <div class="row-actions">
        <button class="secondary" type="button" onclick={() => { paramOpen = false; }}>取消</button>
        <button onclick={applyParams}>替换并填入草稿</button>
      </div>
    {:else}
      <p>未发现 $N、:name、@name 或 ? 占位符。</p>
      <div class="row-actions"><button class="secondary" type="button" onclick={() => { paramOpen = false; }}>关闭</button></div>
    {/if}
  </Modal>
{/if}

{#if snippetOpen}
  <Modal title="SQL 片段" wide close={() => { snippetOpen = false; }}>
    {#each SNIPPET_GROUPS as group (group.label)}
      <h3>{group.label}</h3>
      <div class="snippet-grid">
        {#each group.items as item (item.label)}
          <button type="button" class="secondary snippet-item" onclick={() => insertSnippet(item.text)}>{item.label}</button>
        {/each}
      </div>
    {/each}
  </Modal>
{/if}
