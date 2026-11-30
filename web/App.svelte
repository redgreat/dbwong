<script>
  import { onMount } from 'svelte';
  import AdminWorkspace from './admin/AdminWorkspace.svelte';
  import PasswordDialog from './shared/components/PasswordDialog.svelte';
  import AdminDialog from './admin/AdminDialog.svelte';
  import Toast from './shared/components/Toast.svelte';
  import AuditPage from './admin/pages/AuditPage.svelte';
  import ReleasesPage from './admin/pages/ReleasesPage.svelte';
  import PersonalScripts from './client/PersonalScripts.svelte';
  import PersonalConnections from './client/PersonalConnections.svelte';
  import ClientSettings from './client/ClientSettings.svelte';
  import './client/client-shell.css';
  import Workbench from './client/Workbench.svelte';
  import databaseIcon from './shared/database.svg?inline';
  import { api } from './shared/api.js';
  import { menus } from './admin/catalog.js';
  const admin = location.pathname.startsWith('/admin');
  const detailId = location.pathname.match(/^\/admin\/connections\/(CN\d{10})$/)?.[1];
  let view = $state('connections');
  let data = $state(null);
  let dark = $state(false);
  let ready = $state(false);
  let notices = $state([]);
  let sequence = 0;
  const personalMenus = {workbench:'我的工作台', connections:'我的连接', scripts:'我的脚本', audit:'审计日志', releases:'发布审核', settings:'工作台设置'};
  const personalHash = location.hash.slice(1);
  let personalView = $state(Object.hasOwn(personalMenus,personalHash) ? personalHash : 'workbench');
  let modal = $state(null);
  let toolRevision = $state(0);
  function report(text, error = false) {
    if (!text) return;
    const id = ++sequence;
    notices = [...notices.slice(-3), {id, text, error}];
    setTimeout(() => { notices = notices.filter(item => item.id !== id); }, 4500);
  }
  function open(action, row = null) { profileOpen = false; modal = {action, row}; }
  function close() { modal = null; }
  async function saved() {
    modal = null;
    report('操作已保存');
    try { await refresh(); }
    catch { report('已保存，刷新列表失败。请重新加载页面。', true); }
  }
  let busy = $state(false);
  const year = new Date().getFullYear();
  let username = $state('');
  let drawerOpen = $state(localStorage.getItem('dbwong-drawer') === 'open');
  let profileOpen = $state(false);
  let pageTitle = $derived(!ready ? '正在加载…' : !data ? (admin ? '管理后台登录' : '登录工作台') : !admin ? personalMenus[personalView] : detailId ? '连接详情' : menus[view]);

  function toggleDrawer() {
    drawerOpen = !drawerOpen;
    localStorage.setItem('dbwong-drawer', drawerOpen ? 'open' : 'closed');
  }
  async function refresh() {
    const profile = await api('/api/me');
    if (admin && !profile.admin) { location.replace('/'); return; }
    const result = await api(admin ? '/api/admin' : '/api/connections');
    username = profile.name;
    data = admin ? result : {connections: result};
  }
  let refreshing = $state(false);
  async function refreshPage() {
    refreshing = true;
    try { await refresh(); }
    catch (error) { report(error.message, true); }
    finally { refreshing = false; }
  }
  function navigate(next) {
    if (detailId) { location.assign('/admin#' + next); return; }
    view = next;
    history.replaceState(null, '', '/admin#' + next);
  }
  let sidebarOpen = $state(localStorage.getItem('dbwong-client-sidebar') !== 'closed');
  function toggleSidebar() {
    sidebarOpen = !sidebarOpen;
    localStorage.setItem('dbwong-client-sidebar', sidebarOpen ? 'open' : 'closed');
  }
  let workbench = $state();
  function openScript(connection, script) {
    if (workbench?.openSavedScript(connection,script)) selectPersonal('workbench');
  }
  function selectPersonal(key) {
    personalView = key;
    history.replaceState(null, '', key === 'workbench' ? '/' : '/#' + key);
  }
  function syncView() {
    const key = location.hash.slice(1);
    if (admin && Object.hasOwn(menus,key)) view = key;
    if (!admin) personalView = Object.hasOwn(personalMenus,key) ? key : 'workbench';
  }
  function toggleTheme() {
    dark = !dark;
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    localStorage.setItem('dbwong-theme', document.documentElement.dataset.theme);
  }
  async function login(event) {
    event.preventDefault();
    busy = true;
    try {
      await api('/api/login', Object.fromEntries(new FormData(event.currentTarget)));
      await refresh();
    } catch (error) { report(error.message, true); }
    finally { busy = false; }
  }
  async function logout() {
    try { await api('/api/logout', {}); location.reload(); }
    catch (error) { report(error.message, true); }
  }
  onMount(() => {
    dark = localStorage.getItem('dbwong-theme') === 'dark';
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    syncView();
    refresh()
      .catch(error => { if (error.status !== 401) report(error.message, true); })
      .finally(() => { ready = true; });
  });
</script>

<svelte:head>
  <title>{pageTitle}</title>
  <link rel="icon" type="image/svg+xml" href={databaseIcon}>
</svelte:head>
<svelte:window onhashchange={syncView} onclick={() => { profileOpen = false; }} onkeydown={(event) => { if (event.key === 'Escape') profileOpen = false; }} />
<header class:client-toolbar={!!data && !admin}>
  {#if admin && data}
    <button class="icon-button" type="button" aria-label={drawerOpen ? '收起导航' : '展开导航'} aria-expanded={drawerOpen} onclick={toggleDrawer}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6h16M4 12h16M4 18h16"/></svg>
    </button>
  {/if}
  <strong><img class="mark" src={databaseIcon} alt="数据库"></strong>
  {#if data && !admin}
    <nav aria-label="工作台导航" class="client-toolbar-nav">
      {#each Object.entries(personalMenus).filter(([key]) => key !== 'settings') as [key,name]}
        <button type="button" aria-pressed={personalView === key} onclick={() => selectPersonal(key)}>{name}</button>
      {/each}
    </nav>
    <button class="icon-button" aria-label="工作台设置" aria-pressed={personalView === 'settings'} title="工作台设置" onclick={() => selectPersonal('settings')}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="3"/><path d="M12 2v3m0 14v3M2 12h3m14 0h3M5 5l2.2 2.2m9.6 9.6L19 19M5 19l2.2-2.2m9.6-9.6L19 5"/><circle cx="12" cy="12" r="7"/></svg>
    </button>
  {/if}
  <button class="icon-button" type="button" aria-label={dark ? '切换浅色主题' : '切换深色主题'} onclick={toggleTheme}>
    <svg viewBox="0 0 24 24" aria-hidden="true">
      {#if dark}<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l2 2m10 10 2 2M5 19l2-2M17 7l2-2"/>
      {:else}<path d="M20 15.5A8 8 0 0 1 8.5 4 8 8 0 1 0 20 15.5Z"/>{/if}
    </svg>
  </button>
  {#if data}
    <div class="profile">
      <button type="button" aria-expanded={profileOpen} onclick={(event) => { event.stopPropagation(); profileOpen = !profileOpen; }}>{username}<span aria-hidden="true">⌄</span></button>
      {#if profileOpen}
        <div class="profile-popover">
          <button type="button" onclick={() => open('change_password')}>修改密码</button>
          <button type="button" onclick={logout}>退出登录</button>
        </div>
      {/if}
    </div>
  {/if}
</header>

<div class="app-shell" class:admin-page={admin && !!data} class:admin-active={admin && !!data && drawerOpen} class:client-shell={!!data && !admin} class:workspace-view={!!data && !admin && personalView === 'workbench'} class:signin={ready && !data}>
  {#if admin && data && drawerOpen}
    <aside id="admin-nav"><nav aria-label="后台菜单">
      {#each Object.entries(menus) as [key, name]}
        <button type="button" aria-pressed={view === key} onclick={() => navigate(key)}>{name}</button>
      {/each}
    </nav></aside>
  {/if}
  <main>
    {#if admin || !data || personalView !== 'workbench'}<h1>{pageTitle}</h1>{/if}
    {#if ready && !data}
      <form id="login" onsubmit={login}>
        <label>账号<input name="name" required autocomplete="username"></label>
        <label>密码<input name="password" type="password" required autocomplete="current-password"></label>
        <button disabled={busy}>登录</button>
      </form>
    {:else if data}
      <div id="content">
        {#if admin}
          {#key view}
            <AdminWorkspace {data} {view} {detailId} {open} {refreshPage} {refreshing} {report} {toolRevision} />
          {/key}
        {:else}
          <div class="workspace-host" hidden={personalView !== 'workbench'}>
            <Workbench bind:this={workbench} {data} {refreshPage} {refreshing} {report} {sidebarOpen} {toggleSidebar} {username} />
          </div>
          {#if personalView === 'connections'}
            <PersonalConnections connections={data.connections} {refreshPage} {refreshing} />
          {:else if personalView === 'scripts'}
            <PersonalScripts {report} connections={data.connections} onOpen={openScript} />
          {:else if personalView === 'audit'}
            <AuditPage {report} />
          {:else if personalView === 'releases'}
            <ReleasesPage {report} />
          {:else if personalView === 'settings'}
            <ClientSettings {dark} {toggleTheme} {sidebarOpen} {toggleSidebar} />
          {/if}
        {/if}
      </div>
    {/if}
  </main>
  <footer>Copyright © wangcw {year === 2026 ? '2026' : '2026-' + year}</footer>
</div>


<Toast {notices} />

{#if modal?.action === 'change_password'}
  <PasswordDialog onClose={close} />
{:else if modal}
  <AdminDialog {modal} {data} onClose={close} onSaved={saved} {report} onToolChange={() => { toolRevision += 1; }} />
{/if}
