<script>
  import ToolbarSettings from './ToolbarSettings.svelte';
  let { dark, toggleTheme, sidebarOpen, toggleSidebar, toolbar, onToolbarChange } = $props();
  const desktop = typeof window.ipc?.postMessage === 'function';
</script>

<section class="client-settings" aria-label="工作台设置">
  <div class="client-settings-nav"><h2>设置</h2><a href="#settings" aria-current="page">常规</a></div>
  <div class="client-settings-form">
    <h2>常规设置</h2>
    <label class="setting-row">
      <span>界面主题</span>
      <select value={dark ? 'dark' : 'light'} onchange={toggleTheme}>
        <option value="light">浅色</option><option value="dark">深色</option>
      </select>
    </label>
    <label class="setting-row"><span>显示连接与对象侧栏</span><input type="checkbox" checked={sidebarOpen} onchange={toggleSidebar}></label>
    {#if desktop}
      <div class="setting-row"><span>关闭行为与软件使用协议</span>
        <button class="secondary" onclick={() => window.ipc.postMessage('open-client-settings')}>客户端设置</button>
      </div>
    {/if}
    <h2>顶栏工具</h2>
    <ToolbarSettings {toolbar} {onToolbarChange} />
  </div>
</section>

<style>
  .client-settings { display:grid; grid-template-columns:170px minmax(0,1fr); padding:0; min-height:320px; }
  .client-settings-nav { padding:18px; border-inline-end:1px solid var(--line); }
  .client-settings-nav a { display:block; padding:8px; margin-top:10px; background:var(--soft); border-radius:6px; }
  .client-settings-form { padding:22px; }
  .setting-row { min-height:58px; display:flex; align-items:center; justify-content:space-between; gap:12px; border-bottom:1px solid var(--line); }
  select { width:130px; }
  input[type=checkbox] { width:18px; min-height:18px; }
  @media(max-width:600px){.client-settings{grid-template-columns:minmax(0,1fr)}.client-settings-nav{display:none}}
</style>
