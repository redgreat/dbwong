<script>
  let { engine, object, onDraft } = $props();
  let operation = $state('add');
  let column = $state('');
  let type = $state('');
  let index = $state('');
  let indexColumns = $state('');
  let notNull = $state(false);
  let copied = $state(false);
  const presets = {
    postgres:{integer:'integer',text:'text',boolean:'boolean',date:'date',decimal:'numeric(18, 2)'},
    mysql:{integer:'int',text:'varchar(255)',boolean:'boolean',date:'date',decimal:'decimal(18, 2)'},
    mssql:{integer:'int',text:'nvarchar(255)',boolean:'bit',date:'date',decimal:'decimal(18, 2)'}
  };
  const types = presets[engine] ?? presets.postgres;

  function ident(value) {
    return engine === 'mysql' ? '`' + value.replaceAll('`','``') + '`' :
      engine === 'mssql' ? '[' + value.replaceAll(']',']]') + ']' : '"' + value.replaceAll('"','""') + '"';
  }

  const member = $derived(object.columns.some(row => row[0] === column));
  const selectedIndex = $derived(object.indexes.find(row => row[0] === index));
  const resolvedType = $derived(type.trim() || types.integer);
  const indexList = $derived(indexColumns.split(',').map(value => value.trim()).filter(Boolean));

  const sql = $derived.by(() => {
    if (operation === 'drop-index') {
      if (!selectedIndex) return '';
      return engine === 'postgres'
        ? 'DROP INDEX ' + ident(index) + ';'
        : 'DROP INDEX ' + ident(index) + ' ON ' + ident(object.schema) + '.' + ident(object.object) + ';';
    }
    if (!column.trim() && operation !== 'index') return '';
    const table = ident(object.schema) + '.' + ident(object.object);
    if (operation === 'add') {
      return member ? '' : 'ALTER TABLE ' + table + (engine === 'mssql' ? ' ADD ' : ' ADD COLUMN ') + ident(column) + ' ' + resolvedType + (notNull ? ' NOT NULL' : '') + ';';
    }
    if (operation === 'index') {
      const columns = indexList.length ? indexList : [column];
      if (!index.trim() || !columns.length) return '';
      return 'CREATE INDEX ' + ident(index) + ' ON ' + table + ' (' + columns.map(ident).join(', ') + ');';
    }
    if (!column.trim()) return '';
    if (operation === 'drop') {
      return member ? 'ALTER TABLE ' + table + ' DROP COLUMN ' + ident(column) + ';' : '';
    }
    if (operation === 'alter') {
      if (!member) return '';
      return engine === 'mysql'
        ? 'ALTER TABLE ' + table + ' MODIFY COLUMN ' + ident(column) + ' ' + resolvedType + ';'
        : 'ALTER TABLE ' + table + ' ALTER COLUMN ' + ident(column) + (engine === 'postgres' ? ' TYPE ' : ' ') + resolvedType + ';';
    }
    return '';
  });

  function copySql() {
    void navigator.clipboard.writeText(sql).then(() => { copied = true; }, () => { copied = false; });
  }
</script>

<details class="structure-preview">
  <summary>结构变更 SQL</summary>
  <div class="workbench-browser">
    <label>变更类型<select bind:value={operation} onchange={() => {column=''; index=''; indexColumns='';}}>
      <option value="add">新增字段</option><option value="drop">删除字段</option>
      <option value="alter">修改字段类型</option><option value="index">新增索引</option>
      <option value="drop-index">删除索引</option>
    </select></label>
    {#if operation === 'add'}
      <label>字段名<input bind:value={column} maxlength="128"></label>
      <label>字段类型<input bind:value={type} list="structure-types" placeholder={types.integer} maxlength="64"></label>
      <label>不允许为空<input type="checkbox" bind:checked={notNull}></label>
    {:else if operation === 'drop-index'}
      <label>索引<select bind:value={index}><option value="">选择索引</option>{#each object.indexes as [name] (name)}<option value={name}>{name}</option>{/each}</select></label>
    {:else}
      <label>字段<select bind:value={column}><option value="">选择字段</option>{#each object.columns as [name]}<option value={name}>{name}</option>{/each}</select></label>
      {#if operation === 'alter'}
        <label>新类型<input bind:value={type} list="structure-types" placeholder={types.integer} maxlength="64"></label>
      {/if}
      {#if operation === 'index'}
        <label>索引名<input bind:value={index} maxlength="128"></label>
        <label>索引列（逗号分隔）<input bind:value={indexColumns} placeholder={column || '列名'} maxlength="256"></label>
      {/if}
    {/if}
    <datalist id="structure-types">{#each Object.entries(types) as [key, value] (key)}<option value={value}>{key}</option>{/each}</datalist>
    {#if sql}
      <pre>{sql}</pre>
      <div class="row-actions">
        <button class="secondary" type="button" onclick={() => onDraft(sql)}>填入草稿</button>
        <button class="secondary" type="button" onclick={copySql}>{copied ? '已复制' : '复制 SQL'}</button>
      </div>
    {/if}
  </div>
</details>
