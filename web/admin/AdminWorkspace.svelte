<script>
  import ConnectionsPage from './connections/ConnectionsPage.svelte';
  import AccountsPage from './access/AccountsPage.svelte';
  import GroupsPage from './access/GroupsPage.svelte';
  import SourcesPage from './pages/SourcesPage.svelte';
  import ScriptsPage from './pages/ScriptsPage.svelte';
  import ReleasesPage from './pages/ReleasesPage.svelte';
  import SettingsPage from './pages/SettingsPage.svelte';
  import AuditPage from './pages/AuditPage.svelte';
  let { data, view, detailId, open, refreshPage, refreshing, report, toolRevision } = $props();
</script>

{#if detailId || view === 'connections'}
  <ConnectionsPage {data} {detailId} {open} {refreshPage} {refreshing} {report} />
{:else if view === 'accounts'}
  <AccountsPage {data} {open} {refreshPage} {refreshing} {report} {toolRevision} />
{:else if view === 'groups'}
  <GroupsPage {data} {open} {refreshPage} {refreshing} />
{:else if view === 'sources'}
  <SourcesPage {data} {open} {refreshPage} {refreshing} {report} />
{:else if view === 'scripts'}
  <ScriptsPage {report} />
{:else if view === 'releases'}
  <ReleasesPage {report} admin />
{:else if view === 'settings'}
  <SettingsPage {data} {open} {refreshPage} {refreshing} />
{:else if view === 'audit'}
  <AuditPage {report} />
{/if}
