<script>
  import { TOOLBAR_ITEMS, groupKeys, orderGroup } from './toolbar.js';

  let { toolbar, onToolbarChange } = $props();
  const groups = [
    { key: 'left', label: '左侧（常用）' },
    { key: 'right', label: '右侧（次常用）' },
    { key: 'controls', label: '右侧控件' },
  ];
  const isMenuKey = (key) => groupKeys('menu').includes(key);
  let drag = $state(null);
  let target = $state(null);

  const rows = $derived(groups.map((group) => ({
    ...group,
    keys: orderGroup(toolbar.order, group.key),
  })));

  function patch(value) {
    onToolbarChange?.({ ...toolbar, ...value });
  }

  function toggle(key, visible) {
    const enabled = visible !== false;
    const pinned = enabled ? toolbar.pinned : toolbar.pinned.filter((item) => item !== key);
    patch({ visibility: { ...toolbar.visibility, [key]: enabled }, pinned });
  }

  function togglePin(key) {
    patch({ pinned: toolbar.pinned.includes(key) ? toolbar.pinned.filter((item) => item !== key) : [...toolbar.pinned, key] });
  }

  function reorder(group, keys) {
    const groupSet = new Set(groupKeys(group));
    let index = 0;
    patch({ order: toolbar.order.map((key) => (groupSet.has(key) ? keys[index++] : key)) });
  }

  function start(event, key) {
    if (event.button !== 0) return;
    const handle = event.currentTarget;
    handle.setPointerCapture(event.pointerId);
    drag = { key, pointerId: event.pointerId, x: event.clientX, y: event.clientY, active: false, handle };
  }

  function move(event, group) {
    const current = drag;
    if (!current || current.pointerId !== event.pointerId) return;
    if (!current.active && Math.hypot(event.clientX - current.x, event.clientY - current.y) < 5) return;
    current.active = true;
    const row = document.elementFromPoint(event.clientX, event.clientY)?.closest?.('[data-toolbar-setting-key]');
    const key = row?.dataset.toolbarSettingKey;
    if (!row || !key || key === current.key) {
      target = null;
      return;
    }
    const rect = row.getBoundingClientRect();
    target = { key, after: event.clientY >= rect.top + rect.height / 2, group };
  }

  function finish(event) {
    const current = drag;
    if (!current || current.pointerId !== event.pointerId) return;
    const drop = target;
    if (current.active && drop && drop.group === rows.find((row) => row.keys.includes(current.key))?.key) {
      const keys = rows.find((row) => row.key === drop.group).keys.filter((key) => key !== current.key);
      const index = keys.indexOf(drop.key);
      if (index >= 0) {
        keys.splice(index + (drop.after ? 1 : 0), 0, current.key);
        reorder(drop.group, keys);
      }
    }
    drag = null;
    target = null;
  }

  function cancel() {
    drag = null;
    target = null;
  }
</script>

<div class="toolbar-settings">
  <p class="toolbar-settings-hint">拖动排序，开关控制是否显示；带图钉的项可固定到左侧。</p>
  {#each rows as group (group.key)}
    <div class="toolbar-settings-group" data-toolbar-setting-group={group.key}>
      <h3>{group.label}</h3>
      <div class="toolbar-settings-list">
        {#each group.keys as key (key)}
          {@const item = TOOLBAR_ITEMS[key]}
          <div class="toolbar-settings-row" data-toolbar-setting-key={key}
            class:toolbar-settings-dragging={drag?.active && drag.key === key}>
            {#if target?.key === key}
              <span class="toolbar-settings-drop" class:after={target.after}></span>
            {/if}
            <label class="toolbar-settings-switch">
              <input type="checkbox" checked={toolbar.visibility[key] !== false}
                onchange={(event) => toggle(key, event.currentTarget.checked)}>
              <span>{item.label}</span>
            </label>
            {#if isMenuKey(key)}
              <button type="button" class="toolbar-settings-icon" class:active={toolbar.pinned.includes(key)}
                title={toolbar.pinned.includes(key) ? '取消固定到左侧' : '固定到左侧'}
                aria-pressed={toolbar.pinned.includes(key)} onclick={() => togglePin(key)}>
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 17v5"/><path d="M9 3h6l1 6 3 3v2H5v-2l3-3z"/></svg>
              </button>
            {/if}
            <button type="button" class="toolbar-settings-icon toolbar-settings-grip" title="拖动排序"
              aria-label={'排序 ' + item.label}
              onpointerdown={(event) => start(event, key)}
              onpointermove={(event) => move(event, group.key)}
              onpointerup={finish} onpointercancel={cancel} onlostpointercapture={cancel}
              onclick={(event) => event.stopPropagation()}>
              <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 6h.01M9 12h.01M9 18h.01M15 6h.01M15 12h.01M15 18h.01"/></svg>
            </button>
          </div>
        {/each}
      </div>
    </div>
  {/each}
</div>

<style>
  .toolbar-settings{display:grid;gap:14px}
  .toolbar-settings-hint{color:var(--muted);font-size:12px;margin:0}
  .toolbar-settings-group h3{font-size:13px;font-weight:600;margin-bottom:6px}
  .toolbar-settings-list{display:grid;gap:2px}
  .toolbar-settings-row{position:relative;display:flex;align-items:center;gap:6px;padding:4px 6px;border-radius:6px}
  .toolbar-settings-row:hover{background:var(--soft)}
  .toolbar-settings-dragging{opacity:.4}
  .toolbar-settings-drop{position:absolute;left:0;right:0;height:2px;background:var(--action);z-index:1;pointer-events:none}
  .toolbar-settings-drop.after{bottom:-1px}
  .toolbar-settings-drop:not(.after){top:-1px}
  .toolbar-settings-switch{display:flex;align-items:center;gap:8px;flex:1;cursor:pointer;font-weight:450}
  .toolbar-settings-switch input{width:auto;min-height:0}
  .toolbar-settings-icon{display:grid;place-items:center;width:26px;height:26px;border:1px solid transparent;border-radius:6px;background:transparent;color:var(--muted);cursor:pointer}
  .toolbar-settings-icon:hover{background:var(--soft);color:var(--ink)}
  .toolbar-settings-icon.active{color:var(--action);background:var(--soft)}
  .toolbar-settings-grip{touch-action:none;cursor:grab}
</style>
