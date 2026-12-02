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
  import Agent from './client/Agent.svelte';
  import ClientToolbar from './client/ClientToolbar.svelte';
  import QuickOpen from './client/QuickOpen.svelte';
  import { quickOpenOpen } from './client/quickOpen.js';
  import Workbench from './client/Workbench.svelte';
  import { api } from './shared/api.js';
  import { menus } from './admin/catalog.js';
  import { loadToolbar, saveToolbar } from './client/toolbar.js';
  import { applyAppearance, loadAppearance, saveAppearance } from './shared/theme.js';
  import { clientSurface } from './client/clientBus.js';
  import databaseIcon from './shared/database.svg?inline';
  import './client/client-shell.css';

  const admin = location.pathname.startsWith('/admin');
  const detailId = location.pathname.match(/^\/admin\/connections\/(CN\d{10})$/)?.[1];
  let view = $state('connections');
  let data = $state(null);
  let dark = $state(false);
  let ready = $state(false);
  let notices = $state([]);
  let sequence = 0;
  let personalView = $state('workbench');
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
  let username = $state('');
  let drawerOpen = $state(localStorage.getItem('dbwong-drawer') === 'open');
  let profileOpen = $state(false);
  let toolbar = $state(loadToolbar(''));
  let toolbarUser = $state('');

  function adoptToolbar(name) {
    if (toolbarUser === name) return;
    toolbarUser = name;
    toolbar = loadToolbar(name);
  }
  function updateToolbar(next) {
    toolbar = next;
    saveToolbar(toolbarUser, next);
  }
  function toggleDrawer() {
    drawerOpen = !drawerOpen;
    localStorage.setItem('dbwong-drawer', drawerOpen ? 'open' : 'closed');
  }
  async function refresh() {
    const profile = await api('/api/me');
    if (admin && !profile.admin) { location.replace('/'); return; }
    adoptToolbar(profile.name);
    username = profile.name;
    appearance = loadAppearance(username);
    applyAppearance(dark, appearance);
    const result = await api(admin ? '/api/admin' : '/api/connections');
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
  function openScript(connectionId, script) {
    if (workbench?.openSavedScript(connectionId,script)) selectPersonal('workbench');
  }
  function openConnectionFromPalette(connection) {
    selectPersonal('workbench');
    workbench?.openConnection?.(connection);
  }
  function openObjectFromPalette(connection, schema, object) {
    selectPersonal('workbench');
    workbench?.openObject?.(connection, schema, object);
  }
  function openScriptFromPalette(connectionId, script) {
    openScript(connectionId, script);
  }
  function paletteAction(key) {
    if (key === 'action:new-query') {
      const connection = data.connections.find(row => row.id === $clientSurface.connectionId);
      if (connection) openConnectionFromPalette(connection);
      else report('请先在左侧选择一个连接。', true);
    } else if (key === 'action:close-all') {
      workbench?.closeAllTabs?.();
    }
  }
  function selectPersonal(key) {
    personalView = key;
    history.replaceState(null, '', key === 'workbench' ? '/' : '/#' + key);
  }
  function syncView() {
    const key = location.hash.slice(1);
    if (admin && Object.hasOwn(menus,key)) view = key;
    if (!admin && ['workbench','connections','scripts','audit','releases','settings','agent'].includes(key)) personalView = key;
  }
  let appearance = $state(loadAppearance(''));
  function applyTheme() {
    applyAppearance(dark, appearance);
    localStorage.setItem('dbwong-theme', dark ? 'dark' : 'light');
    saveAppearance(username, appearance);
  }
  function toggleTheme() {
    dark = !dark;
    applyTheme();
  }
  function changeAccent(accent) {
    appearance = { ...appearance, accent };
    applyTheme();
  }
  function changeDensity(event) {
    appearance = { ...appearance, density: event.currentTarget.value };
    applyTheme();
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
  // 支持 #open=<连接>&object=<schema.table> 深链接（标签分离窗口用）。
  let deepLinkDone = false;
  $effect(() => {
    if (!data || deepLinkDone) return;
    deepLinkDone = true;
    const params = new URLSearchParams(window.location.hash.slice(1));
    const connectionId = params.get('open');
    if (!connectionId) return;
    selectPersonal('workbench');
    const connection = data.connections.find(row => row.id === connectionId);
    if (!connection) {
      report('链接中的连接不可用。', true);
      return;
    }
    openConnectionFromPalette(connection);
    const object = params.get('object');
    if (object) {
      const [schema, table] = object.split('.');
      if (schema && table) workbench?.openObject?.(connection, schema, table);
    }
  });

  onMount(() => {
    dark = localStorage.getItem('dbwong-theme') === 'dark';
    applyAppearance(dark, loadAppearance(username));
    syncView();
    const shortcut = (event) => {
      if ((event.ctrlKey || event.metaKey) && ['p', 'k'].includes(event.key.toLowerCase())) {
        event.preventDefault();
        quickOpenOpen.update(open => !open);
      }
    };
    window.addEventListener('keydown', shortcut);
    refresh()
      .catch(error => { if (error.status !== 401) report(error.message, true); })
      .finally(() => { ready = true; });
    return () => {
      window.removeEventListener('keydown', shortcut);
    };
  });
</script>

<svelte:head>
  <title>{admin ? 'dbwong 管理后台' : 'dbwong 工作台'}</title>
  <link rel="icon" type="image/svg+xml" href={databaseIcon}>
</svelte:head>

{#if admin}
  <header>
    <button class="icon-button" type="button" aria-label={drawerOpen ? '收起导航' : '展开导航'} aria-expanded={drawerOpen} onclick={toggleDrawer}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6h16M4 12h16M4 18h16"/></svg>
    </button>
    <strong><img class="mark" src={databaseIcon} alt="数据库"></strong>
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
  <div class="app-shell admin-page" class:admin-active={!!data && drawerOpen}>
    {#if data && drawerOpen}
      <aside id="admin-nav"><nav aria-label="后台菜单">
        {#each Object.entries(menus) as [key, name]}
          <button type="button" aria-pressed={view === key} onclick={() => navigate(key)}>{name}</button>
        {/each}
      </nav></aside>
    {/if}
    <main>
      <h1>{detailId ? '连接详情' : menus[view]}</h1>
      {#if ready && !data}
        <form id="login" onsubmit={login}>
          <label>账号<input name="name" required autocomplete="username"></label>
          <label>密码<input name="password" type="password" required autocomplete="current-password"></label>
          <button disabled={busy}>登录</button>
        </form>
      {:else if data}
        <div id="content">
          {#key view}
            <AdminWorkspace {data} {view} {detailId} {open} {refreshPage} {refreshing} {report} {toolRevision} />
          {/key}
        </div>
      {/if}
    </main>
    <footer>Copyright © wangcw 2026</footer>
  </div>
{:else}
  <div class="client-app" class:client-signin={ready && !data}>
    <ClientToolbar
      {username} {toolbar} onToolbarChange={updateToolbar} page={personalView}
      onNavigate={selectPersonal} {dark} onToggleTheme={toggleTheme}
      onPassword={() => open('change_password')} onLogout={logout}
      connection={$clientSurface.connection} canQuery={$clientSurface.canQuery} excel={$clientSurface.excel} />
    <main class="client-main">
      {#if ready && !data}
        <form id="login" onsubmit={login}>
          <label>账号<input name="name" required autocomplete="username"></label>
          <label>密码<input name="password" type="password" required autocomplete="current-password"></label>
          <button disabled={busy}>登录</button>
        </form>
      {:else if data}
        <div id="content">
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
            <ClientSettings {dark} {toggleTheme} {sidebarOpen} {toggleSidebar} {toolbar} onToolbarChange={updateToolbar}
              accent={appearance.accent} density={appearance.density} onAccent={changeAccent} onDensity={changeDensity} />
          {:else if personalView === 'agent'}
            <Agent username={username} />
          {/if}
        </div>
      {/if}
    </main>
  </div>
{/if}

<Toast {notices} />

{#if data}
  <QuickOpen connections={data.connections} activeConnectionId={$clientSurface.connectionId}
    onOpenConnection={openConnectionFromPalette} onOpenObject={openObjectFromPalette} onOpenScript={openScriptFromPalette}
    onAction={paletteAction} />
{/if}

{#if modal?.action === 'change_password'}
  <PasswordDialog onClose={close} />
{:else if modal}
  <AdminDialog {modal} {data} onClose={close} onSaved={saved} {report} onToolChange={() => { toolRevision += 1; }} />
{/if}
