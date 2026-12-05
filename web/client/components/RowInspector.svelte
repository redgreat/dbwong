<script>
  let { columns, row, types = [], position, total, onMove, onClose } = $props();
  let copied = $state(false);

  async function copyJson() {
    const value = Object.fromEntries(columns.map(({ name, index }) => [name, row[index] ?? null]));
    try {
      await navigator.clipboard.writeText(JSON.stringify(value, null, 2));
      copied = true;
    } catch { copied = false; }
  }
</script>

<section class="row-inspector" aria-label="行详情">
  <div class="panel-heading">
    <h3>第 {position} / {total} 行</h3>
    <div class="row-actions">
      <button class="secondary" type="button" aria-label="上一行" disabled={position <= 1} onclick={() => onMove(-1)}>上一行</button>
      <button class="secondary" type="button" aria-label="下一行" disabled={position >= total} onclick={() => onMove(1)}>下一行</button>
      <button class="secondary" type="button" onclick={copyJson}>{copied ? '已复制' : '复制 JSON'}</button>
      <button class="secondary" type="button" onclick={onClose}>关闭</button>
    </div>
  </div>
  <dl class="row-inspector-fields">
    {#each columns as { name, index } (index)}
      <dt>{name || '列 ' + (index + 1)}{#if types[index]}<small>{types[index]}</small>{/if}</dt>
      <dd class={row[index] === null ? 'type-null' : ''}>{row[index] ?? 'NULL'}</dd>
    {/each}
  </dl>
</section>
