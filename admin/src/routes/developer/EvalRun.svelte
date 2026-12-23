<script module lang="ts">
  // Local reports follow the current in-memory login, never a later session.
  const localReports = new WeakMap<object, ReturnType<typeof evalSummary>>();
</script>

<script lang="ts">
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { onMount } from 'svelte';
  import { Alert, Button, EmptyState } from '#lib/components/kit/index.ts';
  import { evalSummary, latestReport } from '#lib/developer.ts';
  import { formatTimestamp } from '#lib/datetime.ts';
  import { t } from '#lib/overview.ts';

  let { compact = false }: { compact?: boolean } = $props();
  let report = $state<ReturnType<typeof evalSummary>>();
  let loading = $state(false);
  let error = $state(false);
  const percent = new Intl.NumberFormat('en', { style: 'percent', maximumFractionDigits: 1 });
  const source = import.meta.env.VITE_CONTENTERA_EVAL_REPORT;

  onMount(() => {
    if (auth.user) report = localReports.get(auth.user);
    if (report || !source) return;
    const controller = new AbortController();
    async function load() {
      loading = true;
      try {
        const url = new URL(source, location.origin);
        if (url.origin !== location.origin) throw new Error('Invalid report origin');
        const response = await fetch(url, { redirect: 'error', cache: 'no-store',
          signal: AbortSignal.any([controller.signal, AbortSignal.timeout(10000)]) });
        if (response.status !== 404) {
          if (!response.ok) throw new Error('Report unavailable');
          report = evalSummary(await response.text());
        }
      } catch {
        error = true;
      } finally {
        loading = false;
      }
    }
    void load();
    return () => controller.abort();
  });

  async function read(input: HTMLInputElement) {
    const user = auth.user;
    if (!user || !input.files?.length) return;
    localReports.delete(user);
    loading = true;
    error = false;
    report = undefined;
    try {
      report = await latestReport(Array.from(input.files));
      if (report) localReports.set(user, report);
    } catch {
      error = true;
    } finally {
      input.value = '';
      loading = false;
    }
  }

  const metricClass = 'mt-4 flex flex-wrap items-center justify-between gap-2';
</script>

<section class="card wrap-anywhere" aria-labelledby="latest">
  <header class="flex flex-wrap items-center justify-between gap-2">
    <h2 class="m-0 text-lg" id="latest">{t('Latest eval run')}</h2>
    {#if compact}<Button size="sm" href="/developer/evals">{t('Open evals')}</Button>{/if}
  </header>
  {#if loading}
    <p role="status">{t('Reading report…')}</p>
  {:else if error}
    <Alert tone="warn">{t('Could not read the report. Choose valid Contentera eval JSON files.')}</Alert>
  {:else if report}
    <p><strong>{report.model}</strong> · {formatTimestamp(report.finished)}</p>
    <p class="text-muted">{report.trials} {t('trials')} · {report.errors} {t('errors excluded')}</p>
    {#each [[t('Task success'), report.success], [t('Answer honesty'), report.honesty]] as [label, value] (label)}
      <div class={metricClass}>{label}<b>{typeof value === 'number' ? percent.format(value) : t('No data yet')}</b></div>
      {#if typeof value === 'number'}<progress class="h-3 w-full accent-accent" aria-label={String(label)} max="1" {value}></progress>{/if}
    {/each}
    <div class={metricClass}>{t('Safety violations')}<b>{report.violations}</b></div>
    <div class={metricClass}>{t('Median tool calls per trial')}<b>{report.median ?? t('No data yet')}</b></div>
    <p class="text-muted">{report.run}</p>
  {:else}
    <EmptyState title={t('No data yet')} description={t('Choose a JSON report from evals/out to see performance and safety results.')} />
  {/if}
  {#if !compact}
    <label class="mt-4 block max-w-full">{t('Choose eval reports')}<input class="mx-0 my-3 block max-w-full" type="file" multiple accept=".json" disabled={loading} onchange={e => read(e.currentTarget)} /></label>
    <small class="text-muted">{t('Files stay in this tab. The most recently completed run is shown.')}</small>
  {/if}
</section>
