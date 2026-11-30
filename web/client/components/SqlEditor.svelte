<script>
  import { onMount } from 'svelte';
  import { basicSetup } from 'codemirror';
  import { EditorState } from '@codemirror/state';
  import { EditorView, keymap } from '@codemirror/view';
  import { sql, PostgreSQL, MySQL, MSSQL } from '@codemirror/lang-sql';
  import { gotoLine, openSearchPanel } from '@codemirror/search';
  import { format } from 'sql-formatter';
  import { downloadSql } from '../sqlFile.js';

  let { engine, draft, onDraft, run, explain, script, disabled, schema, objects, report } = $props();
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
  <button class="secondary" type="button" onclick={formatDraft}>格式化</button>
  <button class="secondary" type="button" disabled={!draft} onclick={saveDraft}>保存 SQL 文件</button>
  <label class="secondary sql-file">打开 SQL 文件<input type="file" accept=".sql,text/plain" onchange={openFile}></label>
</div>
<div class="sql-editor" bind:this={host}></div>
