<script>
  let { result } = $props();
  let copied = $state(false);
  async function copy() {
    const escape = value => String(value ?? 'NULL').replaceAll('\t', ' ').replaceAll('\r', ' ').replaceAll('\n', ' ');
    const lines = [result.columns, ...result.rows].map(row => row.map(escape).join('\t'));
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
    {#if result.columns.length}<button class="secondary" onclick={copy}>{copied ? '已复制' : '复制结果'}</button>{/if}
  </div>
  {#if result.columns.length}
    <div class="table-scroll">
      <table aria-label="查询结果">
        <thead><tr>{#each result.columns as column, index}<th scope="col" title={result.types?.[index]}>{column}</th>{/each}</tr></thead>
        <tbody>{#each result.rows as row}<tr>{#each row as value}<td>{value ?? 'NULL'}</td>{/each}</tr>{/each}</tbody>
      </table>
    </div>
  {/if}
{/if}
