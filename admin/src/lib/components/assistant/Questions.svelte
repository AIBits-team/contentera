<!-- The questions the assistant asks before it plans, one at a time. -->
<script lang="ts">
  import type { Chat } from '#lib/agent/chat.svelte.ts';
  import { t } from '#lib/overview.ts';

  let { chat }: { chat: Chat } = $props();
  const uid = $props.id();
  const quiz = $derived(chat.quiz);
  const question = $derived(quiz?.questions[quiz.at]);
  const pick = $derived(quiz?.picks[quiz.at]);
  /** The choice is between designs, so it is made by looking. */
  const pictures = $derived(!!question?.options.some((o) => o.website));
  const chosen = $derived(pick?.options.length === 1 ? question?.options[pick.options[0]]?.website : undefined);
  const last = $derived(!!quiz && quiz.at === quiz.questions.length - 1);
  // Several choices may also be none of them; a single choice needs one.
  const ready = $derived(!!question && !!pick && (question.multiple || pick.options.length > 0 || !!pick.own.trim()));

  let title = $state<HTMLElement>();
  // The next question replaces this one in place, so the reading position moves with it.
  $effect(() => {
    if (question) title?.focus({ preventScroll: true });
  });
</script>

{#if quiz && question && pick}
  <section class="card grid gap-4 max-sm:p-4" aria-labelledby="{uid}-q" data-testid="questions">
    <div class="flex items-center gap-3">
      <span class="text-sm whitespace-nowrap text-muted" data-testid="question-count">Question {quiz.at + 1} of {quiz.questions.length}</span>
      <div class="flex flex-1 gap-1.5" aria-hidden="true">
        {#each quiz.questions.keys() as i (i)}<div class={['h-1 flex-1 rounded-xs', i <= quiz.at ? 'bg-accent' : 'bg-line-soft']}></div>{/each}
      </div>
    </div>
    <div>
      <h2 class="m-0 text-card outline-none" id="{uid}-q" tabindex="-1" bind:this={title}>{question.question}</h2>
      {#if question.help}<p class="mx-0 mt-1 mb-0 text-sm text-muted" id="{uid}-help">{question.help}</p>{/if}
    </div>
    <div class={['grid gap-2', pictures && 'sm:grid-cols-3']} role={question.multiple ? 'group' : 'radiogroup'} aria-labelledby="{uid}-q" aria-describedby={question.help ? `${uid}-help` : undefined}>
      {#each question.options as option, i (quiz.at + '-' + i)}
        {@const on = pick.options.includes(i)}
        <label class={['flex min-h-13 cursor-pointer gap-3 rounded-md border px-4 py-2.5 text-md leading-snug font-normal', pictures ? 'flex-wrap items-start pt-4' : 'items-center', on ? 'border-accent bg-selected' : 'border-line']}>
          <input class="size-5 flex-none" type={question.multiple ? 'checkbox' : 'radio'} name="{uid}-{quiz.at}" checked={on} onchange={() => chat.choose(i)} />
          <span class={[pictures && 'min-w-0 flex-1']}>{option.label}{#if option.help}<span class={['block text-sm', on ? 'text-fg-2' : 'text-muted']}>{option.help}</span>{/if}</span>
          <!-- After the choice in the code: a label belongs to the first control in it, and a page has buttons. -->
          {#if option.website}<div class="order-first w-full">{#await import('#lib/website/FirstScreen.svelte') then { default: FirstScreen }}<FirstScreen document={option.website} />{:catch}{/await}</div>{/if}
        </label>
      {/each}
    </div>
    {#if chosen}
      {#await import('#lib/website/WebsitePreview.svelte') then { default: WebsitePreview }}{#key chosen}<WebsitePreview document={chosen} />{/key}{:catch}{/await}
    {/if}
    <input class="w-full" type="text" maxlength="300" aria-label={t('Something else, in your own words')} placeholder={t('Something else, in your own words')} value={pick.own}
      oninput={(e) => chat.write(e.currentTarget.value)}
      onkeydown={(e) => { if (e.key === 'Enter' && !e.isComposing && ready) { e.preventDefault(); chat.next(); } }} data-testid="own-answer" />
    <div class="flex flex-wrap items-center gap-2">
      {#if quiz.at > 0}<button type="button" onclick={() => chat.back()}>{t('Back')}</button>{/if}
      <button type="button" class="link ml-auto" onclick={() => chat.next(true)} data-testid="question-skip">{t('Decide for me')}</button>
      <button type="button" class="primary" disabled={!ready} onclick={() => chat.next()} data-testid="question-next">{last ? t('Show the plan') : t('Next')}</button>
    </div>
  </section>
{/if}
