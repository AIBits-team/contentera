<!-- A plan of the assistant: offered with its cost, followed step by step, and closed with what it used. -->
<script lang="ts">
  import type { Chat } from '#lib/agent/chat.svelte.ts';
  import { limitFor } from '#lib/agent/estimate.ts';
  import type { PlanRecord } from '#lib/agent/history.ts';
  import { blockedReason, costText, count, money, rangeText, roughly, usable, type ModelOption } from '#lib/agent/models.ts';
  import { t } from '#lib/overview.ts';
  import Icon from '../Icon.svelte';

  interface Props {
    record: PlanRecord;
    chat: Chat;
    /** The plan of the request that runs now, or ran last. */
    current: boolean;
    models: ModelOption[];
    onchange: () => void;
    /** Takes back everything this plan changed. Missing when there is nothing to take back. */
    onundo?: () => void;
  }
  let { record, chat, current, models, onchange, onundo }: Props = $props();
  const uid = $props.id();

  const offered = $derived(!record.started);
  const running = $derived(record.started && !record.outcome);
  let chosen = $derived(chat.model?.id ?? '');
  let capped = $state(true);
  const model = $derived(models.find((m) => m.id === chosen) ?? null);
  const limitText = (limit: { kind: string; value: number }, currency = 'USD') =>
    limit.kind === 'money' ? money(limit.value, currency) : `${count(limit.value)} ${t('tokens')}`;

  const billed = $derived(record.model ? { billing: record.model.billing, price: null } : null);
  const usedText = $derived(
    record.model?.billing === 'per_token'
      ? record.used.cost === null ? t('Price not known') : money(record.used.cost, record.model.currency)
      : billed ? costText(billed, null) : `${count(record.used.tokens)} ${t('tokens')}`
  );
  /** Where the estimate and the real use sit on one line, in percent. */
  const bar = $derived.by(() => {
    if (!record.estimate || !record.used.tokens) return null;
    const [low, high] = record.estimate.tokens;
    const end = Math.max(high, record.used.tokens) * 1.1;
    return {
      left: (low / end) * 100,
      width: ((high - low) / end) * 100,
      used: (record.used.tokens / end) * 100,
      words: `Used ${count(record.used.tokens)} tokens. The estimate was ${roughly(low)} to ${roughly(high)}.`
    };
  });
</script>

<section class="card grid gap-4 max-sm:p-4" aria-labelledby="{uid}-t" data-testid="plan" data-outcome={record.outcome}>
  <div class="flex items-baseline gap-3">
    <h2 class="m-0 flex-1 text-card wrap-anywhere" id="{uid}-t">{record.title}</h2>
    <span class="text-sm whitespace-nowrap text-muted" data-testid="plan-progress">{offered ? `${record.steps.length} ${record.steps.length === 1 ? t('step') : t('steps')}` : `${record.at} of ${record.steps.length} done`}</span>
  </div>

  <ol class="m-0 grid list-none p-0">
    {#each record.steps as step, i (i)}
      {@const done = record.started && i < record.at}
      {@const now = record.started && i === record.at && record.outcome !== 'done'}
      <li class="flex gap-3.5" aria-current={now && running ? 'step' : undefined}>
        <div class="flex flex-col items-center">
          <span class={['grid size-7 flex-none place-items-center rounded-pill border-[1.75px] text-sm font-label', done ? 'border-accent bg-accent text-on-accent' : now ? 'border-accent text-link' : 'border-line text-muted']}>
            {#if done}<Icon name="check" size={16} /><span class="sr-only">{t('Done')}</span>{:else}{i + 1}{/if}
          </span>
          {#if i < record.steps.length - 1}<span class={['min-h-3.5 w-0.5 flex-1', done ? 'bg-accent' : 'bg-line-soft']} aria-hidden="true"></span>{/if}
        </div>
        <div class="min-w-0 flex-1 pt-0.5 pb-4 text-md leading-snug">
          <span class="flex flex-wrap items-center gap-x-2.5 gap-y-1"><b class="font-label wrap-anywhere">{step.title}</b>
            {#if step.approval && !done}<span class="tag info">{t('Needs approval')}</span>{/if}
            {#if now && running && !step.approval}<span class="text-sm text-muted">{t('Now')}</span>{/if}</span>
          {#if step.detail}<span class="text-sm text-muted">{step.detail}</span>{/if}
        </div>
        {#if record.started && step.tokens}<span class="pt-1 text-sm whitespace-nowrap text-muted tabular-nums">{count(step.tokens)} {t('tokens')}</span>{/if}
      </li>
    {/each}
  </ol>

  {#if offered && current && chat.phase === 'plan'}
    {#if models.length}
      <fieldset class="m-0 min-w-0 border-0 border-t border-solid border-line-soft p-0 pt-4" data-testid="estimate">
        <legend class="float-left mb-2 flex w-full flex-wrap items-center gap-2.5 p-0 text-body font-semibold">{t('Which model should do it?')} <span class="tag warn">{t('Estimate')}</span></legend>
        <div class="clear-both grid gap-1">
          {#each models as m (m.id)}
            {@const e = chat.estimate(m)}
            {@const ok = usable(m)}
            <label class={['flex min-h-14 items-center gap-3 rounded-md px-3.5 py-1.5 text-md leading-snug font-normal', ok ? 'cursor-pointer' : 'text-muted', chosen === m.id && 'bg-selected']}>
              <input class="size-5 flex-none" type="radio" name="{uid}-model" value={m.id} bind:group={chosen} disabled={!ok} />
              <span class="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-x-4">
                <span class="min-w-0">{m.name}<span class={['block text-sm tabular-nums', chosen === m.id ? 'text-fg-2' : 'text-muted']}>{ok ? `${m.via}. ${roughly(e.tokens[0])} to ${roughly(e.tokens[1])} tokens` : blockedReason(m)}</span></span>
                {#if ok}<b class="font-label whitespace-nowrap tabular-nums">{rangeText(m, e.cost)}</b>{/if}
              </span>
            </label>
          {/each}
        </div>
        <p class="mx-0 mt-2 mb-0 text-sm text-muted">Includes the {count(chat.run.tokens)} tokens used so far. The real amount depends on how the work goes.</p>
        {#if model}
          <label class="mt-2 flex min-h-11 items-center gap-3 text-md font-normal">
            <input class="size-5 flex-none" type="checkbox" bind:checked={capped} data-testid="plan-limit" />
            <span>Pause and ask me if it goes above {limitText(limitFor(chat.estimate(model)), model.price?.currency)}</span>
          </label>
        {/if}
      </fieldset>
    {/if}
    <div class="flex flex-wrap justify-end gap-2">
      <button type="button" class="link" onclick={onchange} data-testid="change-plan">{t('Change the plan')}</button>
      <button type="button" class="primary min-w-28" disabled={models.length > 0 && !(model && usable(model))} onclick={() => chat.start(model, capped)} data-testid="start-plan">{t('Start')}</button>
    </div>
  {:else if record.outcome && record.used.tokens > 0}
    <div class="grid gap-3 border-t border-line-soft pt-4" data-testid="plan-used">
      <div class="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <h3 class="m-0 text-body">{t('What it used')}</h3>
        <span class="text-md tabular-nums"><b class="font-semibold">{usedText}</b>{record.model ? ` with ${record.model.name}` : ''}</span>
      </div>
      {#if bar}
        <div class="relative h-2.5 rounded-pill bg-line-soft" aria-hidden="true">
          <div class="absolute inset-y-0 rounded-pill bg-chart-low" style:left="{bar.left}%" style:width="{bar.width}%"></div>
          <div class="absolute -top-1 -ml-0.5 h-4.5 w-1 rounded-xs bg-fg" style:left="{bar.used}%"></div>
        </div>
        <p class="m-0 text-sm text-muted">{bar.words}</p>
      {/if}
      <details>
        <summary class="min-h-8 cursor-pointer text-control font-medium text-link">{t('Tokens for each step')}</summary>
        <dl class="m-0 text-control tabular-nums">
          {#each [{ title: t('Questions and plan'), tokens: record.planning }, ...record.steps.filter((s) => s.tokens)] as row, i (i)}
            <div class="flex justify-between gap-4 border-t border-line-soft py-2"><dt>{row.title}</dt><dd class="m-0 text-muted">{count(row.tokens)}</dd></div>
          {/each}
        </dl>
      </details>
    </div>
  {/if}
  {#if onundo}<div><button type="button" onclick={onundo} data-testid="undo-all">{t('Undo all changes')}</button></div>{/if}
</section>
