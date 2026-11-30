<script>
  import { untrack } from 'svelte';
  let {
    title, rows, columns, actions, create, refresh, refreshing = false,
    query = $bindable(''), onSearch, extra, toolbar, more, empty = '暂无记录'
  } = $props();

  const pageSize = 10;
  let draft = $state(untrack(() => query));
  let page = $state(1);
  const pages = $derived(Math.max(1, Math.ceil(rows.length / pageSize)));
  const current = $derived(Math.min(page, pages));
  const start = $derived((current - 1) * pageSize);
  const visible = $derived(rows.slice(start, start + pageSize));

  function search(event) {
    event.preventDefault();
    if (onSearch && refreshing) return;
    query = draft.trim();
    page = 1;
    onSearch?.(query);
  }
</script>

<section class="resource">
  <div class="list-toolbar">
    <form class="list-search" onsubmit={search} role="search" aria-label={title}>
      <label class="query">查询<input bind:value={draft} maxlength={onSearch ? 160 : undefined} placeholder={'搜索' + title}></label>
      <button type="submit" disabled={!!onSearch && refreshing}>搜索</button>
    </form>
    <div class="row-actions">
      {@render toolbar?.()}
      {#if refresh}<button class="secondary" type="button" disabled={refreshing} onclick={refresh}>刷新</button>{/if}
      {#if create}<button type="button" onclick={create}>新增</button>{/if}
    </div>
  </div>
  {@render extra?.()}
  <div class="table-scroll">
    <table aria-label={title}>
      <thead><tr>{#each columns as column}<th scope="col">{column}</th>{/each}{#if actions}<th scope="col">操作</th>{/if}</tr></thead>
      <tbody>
        {#each visible as row}
          <tr>{#each row.cells as cell}<td>{cell}</td>{/each}{#if actions}<td><div class="row-actions">{@render actions(row)}</div></td>{/if}</tr>
        {:else}
          <tr><td class="empty" colspan={columns.length + Number(Boolean(actions))}>{empty}</td></tr>
        {/each}
      </tbody>
    </table>
  </div>
  <div class="list-pagination">
    <span aria-live="polite">共 {rows.length} 条 · 每页 {pageSize} 条</span>
    <div class="row-actions">
      {@render more?.()}
      <button class="secondary" type="button" disabled={current === 1} onclick={() => page = current - 1}>上一页</button>
      <span>第 {current} / {pages} 页</span>
      <button class="secondary" type="button" disabled={current === pages} onclick={() => page = current + 1}>下一页</button>
    </div>
  </div>
</section>
