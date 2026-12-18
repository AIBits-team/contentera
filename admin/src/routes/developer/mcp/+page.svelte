<script lang="ts">
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import { PageHeader } from '#lib/components/kit/index.ts';
  import { t } from '#lib/overview.ts';
  import McpServers from '../McpServers.svelte';
</script>

<svelte:head><title>{t('MCP servers')} · Contentera</title></svelte:head>
<AdminOnly>
  <PageHeader title={t('MCP servers')} />
  <McpServers />
</AdminOnly>
