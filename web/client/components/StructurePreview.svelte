<script>
  let { engine, object, onDraft } = $props();
  let operation = $state('add');
  let column = $state('');
  let type = $state('integer');
  let index = $state('');
  const types = {
    postgres:{integer:'integer',text:'text',boolean:'boolean',date:'date',decimal:'numeric(18, 2)'},
    mysql:{integer:'int',text:'varchar(255)',boolean:'boolean',date:'date',decimal:'decimal(18, 2)'},
    mssql:{integer:'int',text:'nvarchar(255)',boolean:'bit',date:'date',decimal:'decimal(18, 2)'}
  };

  function ident(value) {
    return engine === 'mysql' ? '`' + value.replaceAll('`','``') + '`' :
      engine === 'mssql' ? '[' + value.replaceAll(']',']]') + ']' : '"' + value.replaceAll('"','""') + '"';
  }

  const sql = $derived.by(() => {
    if (!column.trim() || (operation !== 'add' && !object.columns.some(row => row[0] === column))) return '';
    const table = ident(object.schema) + '.' + ident(object.object);
    if (operation === 'add') {
      return 'ALTER TABLE ' + table + (engine === 'mssql' ? ' ADD ' : ' ADD COLUMN ') + ident(column) + ' ' + types[engine][type] + ';';
    }
    if (operation === 'drop') return 'ALTER TABLE ' + table + ' DROP COLUMN ' + ident(column) + ';';
    if (index.trim()) return 'CREATE INDEX ' + ident(index) + ' ON ' + table + ' (' + ident(column) + ');';
    return '';
  });
</script>

<details>
  <summary>结构变更 SQL</summary>
  <div class="workbench-browser">
    <label>变更类型<select bind:value={operation} onchange={() => {column='';}}>
      <option value="add">新增字段</option><option value="drop">删除字段</option><option value="index">新增索引</option>
    </select></label>
    {#if operation === 'add'}
      <label>字段名<input bind:value={column} maxlength="128"></label>
      <label>字段类型<select bind:value={type}>{#each Object.entries(types[engine]) as [key, value]}<option value={key}>{value}</option>{/each}</select></label>
    {:else}
      <label>字段<select bind:value={column}><option value="">选择字段</option>{#each object.columns as [name]}<option value={name}>{name}</option>{/each}</select></label>
      {#if operation === 'index'}<label>索引名<input bind:value={index} maxlength="128"></label>{/if}
    {/if}
    {#if sql}
      <pre>{sql}</pre><button class="secondary" type="button" onclick={() => onDraft(sql)}>填入草稿</button>
    {/if}
  </div>
</details>
