<script>
  let { notices } = $props();
  let panel = $state();
  $effect(() => {
    if (!panel) return;
    if (notices.length) {
      if (panel.matches(':popover-open')) panel.hidePopover();
      panel.showPopover();
    } else if (panel.matches(':popover-open')) panel.hidePopover();
  });
</script>

<div class="toasts" popover="manual" bind:this={panel} aria-live="polite">
  {#each notices as notice (notice.id)}
    <div class:error={notice.error} role={notice.error ? 'alert' : 'status'}>{notice.text}</div>
  {/each}
</div>

<style>
  .toasts { position:fixed; inset:auto 20px 20px auto; margin:0; padding:0; width:min(360px,calc(100vw - 40px)); border:0; background:none; color:inherit; pointer-events:none; }
  .toasts:popover-open { display:grid; gap:8px; }
  .toasts div { border:1px solid var(--line); border-inline-start:4px solid #329366; padding:12px 16px; border-radius:9px; background:var(--surface,#252526); color:var(--ink); box-shadow:0 6px 24px #0005; overflow-wrap:anywhere; }
  .toasts div.error { border-inline-start-color:#df6168; }
</style>
