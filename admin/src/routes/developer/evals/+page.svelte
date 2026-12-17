<script lang="ts">
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import { PageHeader } from '#lib/components/kit/index.ts';
  import { t } from '#lib/overview.ts';
  import EvalRun from '../EvalRun.svelte';
</script>

<svelte:head><title>{t('Evals')} · Contentera</title></svelte:head>
<AdminOnly>
  <PageHeader title={t('Evals')} />
  <EvalRun />
</AdminOnly>
