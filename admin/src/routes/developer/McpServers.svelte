<script lang="ts">
  import { onMount } from 'svelte';
  import { baseUrl, isMock, mockFetch } from '#lib/api/index.ts';
  import { Alert, Button, Dialog } from '#lib/components/kit/index.ts';
  import { connection, endpoints } from '#lib/developer.ts';
  import { metrics, t } from '#lib/overview.ts';

  let { compact = false }: { compact?: boolean } = $props();
  const server = isMock ? 'http://mock.contentera.invalid' : baseUrl;
  let requests = $state<number>();
  let loading = $state(true);
  let selected = $state('');
  let copied = $state<'ok' | 'failed' | null>(null);
  const snippet = $derived(selected ? connection(server, selected) : '');

  onMount(() => {
    const abort = new AbortController();
    async function refresh() {
      try {
        const r = await (mockFetch ?? fetch)(server.replace(/\/+$/, '') + '/metrics', {
          signal: AbortSignal.any([abort.signal, AbortSignal.timeout(8000)]),
          credentials: 'omit', cache: 'no-store', redirect: 'error'
        });
        requests = r.ok ? metrics(await r.text()).get('mcp_requests_total') : undefined;
      } catch {
        requests = undefined;
      } finally {
        loading = false;
      }
    }
    void refresh();
    const timer = setInterval(() => { if (!document.hidden) void refresh(); }, 30000);
    return () => { clearInterval(timer); abort.abort(); };
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(snippet);
      copied = 'ok';
    } catch {
      copied = 'failed';
    }
  }
</script>

<section class="card" aria-labelledby="endpoints">
  <header>
    <h2 id="endpoints">{t('MCP endpoints')}</h2>
    {#if compact}<Button href="/developer/mcp" size="sm">{t('View all')}</Button>{/if}
  </header>
  {#if loading}
    <p role="status">{t('Loading metrics…')}</p>
  {:else if requests == null}
    <Alert tone="warn">{t('No data yet. This server did not return an MCP request counter.')}</Alert>
  {:else}
    <p class="muted"><strong>{requests.toLocaleString()}</strong> {requests === 1 ? t('request across all endpoints since server start') : t('requests across all endpoints since server start')}</p>
  {/if}
  {#each endpoints.slice(0, compact ? 4 : endpoints.length) as [path, description] (path)}
    <div class="endpoint">
      <div><code>{path}</code><div class="muted">{description}</div></div>
      <Button size="sm" aria-label={t('Connect to ') + path} onclick={() => { selected = path; copied = null; }}>{t('Connect')}</Button>
    </div>
  {/each}
</section>

<Dialog open={!!selected} title={t('Connect to ') + selected} onclose={() => selected = ''}>
  {#if isMock}<Alert tone="info">{t('Mock mode. Replace the example host with a running Contentera server.')}</Alert>{/if}
  <p>{t('Add this entry to Cursor’s MCP configuration. Replace <agent-token> locally with a token issued under Agents. Keep the completed file private.')}</p>
  <pre data-testid="connection"><code>{snippet}</code></pre>
  {#if copied === 'failed'}<Alert tone="warn">{t('Select the configuration above and copy it manually.')}</Alert>{/if}
  {#snippet footer()}
    <Button variant="primary" onclick={copy}>{copied === 'ok' ? t('Copied') : t('Copy configuration')}</Button>
  {/snippet}
</Dialog>

<style>
  header, .endpoint { display:flex; align-items:center; justify-content:space-between; gap:var(--space-2); flex-wrap:wrap; }
  h2 { margin:0; font-size:var(--text-lg); }
  .endpoint { padding:var(--space-3) 0; border-top:1px solid var(--border-soft); }
  .endpoint:last-child { padding-bottom:0; }
  .muted { font-size:var(--text-sm); }
  code { overflow-wrap:anywhere; }
  pre { white-space:pre-wrap; padding:var(--space-3); background:var(--surface-2); border-radius:var(--radius-2); user-select:all; }
</style>
