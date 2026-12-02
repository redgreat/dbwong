<script>
  import { onMount } from 'svelte';
  import databaseIcon from '../shared/database.svg?inline';
  import { TOOLBAR_ITEMS, PAGE_LABELS, groupKeys, isPageKey, orderGroup, visibleItem } from './toolbar.js';
  import { quickOpenOpen } from './quickOpen.js';

  let {
    username = '', toolbar, onToolbarChange, page = 'workbench', onNavigate,
    dark = false, onToggleTheme, onPassword, onLogout,
    connection = '', canQuery = false, excel = false,
  } = $props();

  const isMenuKey = (key) => groupKeys('menu').includes(key);
  const leftKeys = $derived(
    orderGroup(toolbar.order, 'left')
      .filter((key) => visibleItem(key, toolbar.visibility) && (!isMenuKey(key) || toolbar.pinned.includes(key))),
  );
  const menuKeys = $derived(
    orderGroup(toolbar.order, 'menu')
      .filter((key) => visibleItem(key, toolbar.visibility) && !toolbar.pinned.includes(key)),
  );
  const rightKeys = $derived(
    orderGroup(toolbar.order, 'right').filter((key) => visibleItem(key, toolbar.visibility)),
  );
  const controlKeys = $derived(
    orderGroup(toolbar.order, 'controls').filter((key) => visibleItem(key, toolbar.visibility)),
  );

  let root = $state();
  let rightBox = $state();
  let centerBox = $state();
  let moreBox = $state();
  let probe = $state();
  let overflowCount = $state(0);
  let menuOpen = $state(false);
  let accountOpen = $state(false);
  let frame = 0;

  const visibleLeft = $derived(leftKeys.slice(0, leftKeys.length - overflowCount));
  const overflowKeys = $derived([...leftKeys.slice(leftKeys.length - overflowCount), ...menuKeys]);
  const centerLabel = $derived(connection || PAGE_LABELS[page] || '');

  function buildProbe() {
    probe.innerHTML = leftKeys
      .map((key) => `<button type="button" class="toolbar-item toolbar-item--text" data-probe-key="${key}"><svg viewBox="0 0 24 24">${TOOLBAR_ITEMS[key].icon}</svg><span>${TOOLBAR_ITEMS[key].label}</span></button>`)
      .join('');
  }

  function measure() {
    if (!root || !rightBox || !centerBox || !probe) return;
    const keys = leftKeys;
    if (!keys.length) {
      overflowCount = 0;
      return;
    }
    const moreWidth = moreBox?.offsetWidth ?? 0;
    const centerWidth = [...centerBox.children].reduce(
      (sum, element) => sum + element.scrollWidth,
      8 * Math.max(0, centerBox.children.length - 1),
    );
    const available = root.clientWidth - rightBox.clientWidth - centerWidth - moreWidth - 24;
    const items = [...probe.querySelectorAll('[data-probe-key]')];
    let used = 0;
    let fit = 0;
    for (const item of items) {
      const width = item.offsetWidth + 2;
      if (fit > 0 && used + width > available) break;
      used += width;
      fit += 1;
    }
    const next = Math.max(0, keys.length - fit);
    if (next !== overflowCount) overflowCount = next;
  }

  function scheduleMeasure() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(measure);
  }

  onMount(() => {
    probe = document.createElement('div');
    probe.setAttribute('aria-hidden', 'true');
    probe.className = 'toolbar-measure';
    root.appendChild(probe);
    buildProbe();
    const observer = new ResizeObserver(scheduleMeasure);
    observer.observe(root);
    window.addEventListener('resize', scheduleMeasure);
    scheduleMeasure();
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
      window.removeEventListener('resize', scheduleMeasure);
      probe?.remove();
    };
  });

  $effect(() => {
    void toolbar;
    void leftKeys;
    if (probe) buildProbe();
    scheduleMeasure();
  });

  function run(key) {
    menuOpen = false;
    accountOpen = false;
    if (isPageKey(key)) { onNavigate?.(key); return; }
    if (key === 'theme') { onToggleTheme?.(); return; }
    if (key === 'account') { accountOpen = !accountOpen; return; }
    if (key === 'logout') { onLogout?.(); return; }
    if (key === 'quickOpen') { quickOpenOpen.set(true); return; }
    if (key === 'newQuery' && !canQuery) return;
    if ((key === 'importExcel' || key === 'exportExcel') && !excel) return;
    window.dispatchEvent(new CustomEvent(`dbwong-toolbar:${key}`));
  }
</script>

<svelte:window onclick={() => { menuOpen = false; accountOpen = false; }} />

<div class="client-toolbar" role="toolbar" aria-label="工作台工具条" bind:this={root}>
  <div class="toolbar-left">
    <img class="toolbar-mark" src={databaseIcon} alt="" aria-hidden="true" />
    {#each visibleLeft as key (key)}
      {@const item = TOOLBAR_ITEMS[key]}
      <button type="button" class="toolbar-item toolbar-item--text" data-toolbar-key={key}
        aria-current={isPageKey(key) && page === key ? 'page' : undefined}
        title={item.label} aria-label={item.label} onclick={() => run(key)}>
        <svg viewBox="0 0 24 24" aria-hidden="true">{@html item.icon}</svg><span>{item.label}</span>
      </button>
    {/each}
  </div>

  <div class="toolbar-center" bind:this={centerBox} title={centerLabel}>
    <span class="toolbar-center-label">{centerLabel}</span>
    {#if username}<span class="toolbar-center-user">{username}</span>{/if}
  </div>

  <div class="toolbar-right" bind:this={rightBox}>
    {#each rightKeys as key (key)}
      {@const item = TOOLBAR_ITEMS[key]}
      <button type="button" class="toolbar-item" data-toolbar-key={key}
        aria-pressed={key === 'account' ? accountOpen : undefined}
        title={item.label} aria-label={item.label}
        onclick={(event) => { event.stopPropagation(); run(key); }}>
        <svg viewBox="0 0 24 24" aria-hidden="true">{@html item.icon}</svg>
      </button>
    {/each}
    <button type="button" class="toolbar-item toolbar-more" bind:this={moreBox}
      aria-expanded={menuOpen} aria-label="更多操作" title="更多操作"
      onclick={(event) => { event.stopPropagation(); menuOpen = !menuOpen; }}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6h16M4 12h16M4 18h16"/></svg>
      <span>更多</span>
    </button>
    {#each controlKeys as key (key)}
      {@const item = TOOLBAR_ITEMS[key]}
      <button type="button" class="toolbar-item" data-toolbar-key={key}
        aria-current={isPageKey(key) && page === key ? 'page' : undefined}
        title={item.label} aria-label={item.label}
        onclick={(event) => { event.stopPropagation(); run(key); }}>
        <svg viewBox="0 0 24 24" aria-hidden="true">{@html item.icon}</svg>
      </button>
    {/each}
  </div>
</div>

{#if menuOpen}
  <div class="toolbar-popover toolbar-menu">
    {#each overflowKeys as key (key)}
      {@const item = TOOLBAR_ITEMS[key]}
      <button type="button" onclick={() => run(key)}>
        <svg viewBox="0 0 24 24" aria-hidden="true">{@html item.icon}</svg><span>{item.label}</span>
      </button>
    {:else}<p class="toolbar-empty">没有可显示的操作</p>{/each}
  </div>
{/if}

{#if accountOpen}
  <div class="toolbar-popover toolbar-account">
    <button type="button" onclick={() => { accountOpen = false; onPassword?.(); }}>修改密码</button>
    <button type="button" class="destructive" onclick={() => { accountOpen = false; onLogout?.(); }}>退出登录</button>
  </div>
{/if}
