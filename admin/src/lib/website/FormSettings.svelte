<!-- The questions of a form, where the answers go, and what visitors read after sending. -->
<script lang="ts">
  import { displayName } from '#lib/collection-name.ts';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Field from '../components/kit/Field.svelte';
  import Icon from '../components/Icon.svelte';
  import { live } from '../stores/live.svelte.ts';
  import AnswerStore from './AnswerStore.svelte';
  import { completeStore } from './answers';
  import type { Options } from './catalog';
  import { formSpec } from './form';
  import { message } from './publishing';
  import { maxQuestions, questionKinds, type Question, type QuestionKind } from './questions';
  import type { Block } from './site';
  let { block, save }: { block: Block; save: (b: Block) => void } = $props();
  const o = $derived(block.settings ?? {});
  const questions = $derived(formSpec(block).questions);
  const place = $derived(live.schema?.collections.find((c) => c.name === o.source));
  const homeless = $derived(o.source ? questions.filter((q) => !q.field) : []);
  let dialog = $state<'' | 'add' | 'edit' | 'store'>(''),
    draft = $state<Question>({ id: '', label: '', kind: 'short' }),
    choices = $state(''),
    from = $state(-1),
    over = $state(-1),
    busy = $state(false),
    error = $state(''),
    said = $state('');
  const problem = $derived(
    !draft.label.trim()
      ? 'Write the question.'
      : draft.kind === 'choice' && !choices.trim()
        ? 'Write at least one choice.'
        : ''
  );
  function patch(delta: Options) {
    save({ ...block, settings: { ...o, ...delta } });
  }
  function edit(q: Question) {
    draft = { ...q };
    choices = (q.choices ?? []).join('\n');
    dialog = 'edit';
  }
  function add(kind: QuestionKind) {
    edit({ id: crypto.randomUUID().slice(0, 8), label: '', kind, ...(kind === 'choice' ? { choices: [] } : {}) });
  }
  function finish() {
    const { required, ...rest } = draft;
    const next: Question = {
      ...rest,
      label: draft.label.trim(),
      ...(required ? { required } : {}),
      ...(draft.kind === 'choice' ? { choices: [...new Set(choices.split('\n').map((c) => c.trim()).filter(Boolean))] } : {})
    };
    const known = questions.some((q) => q.id === next.id);
    patch({ questions: known ? questions.map((q) => (q.id === next.id ? next : q)) : [...questions, next] });
    dialog = '';
  }
  function move(i: number, to: number) {
    if (i < 0 || to < 0 || to >= questions.length || i === to) return;
    const next = [...questions];
    next.splice(to, 0, ...next.splice(i, 1));
    said = next[to].label + ' is now question ' + (to + 1) + ' of ' + next.length + '.';
    patch({ questions: next });
  }
  async function complete() {
    busy = true;
    error = '';
    try {
      const settings = await completeStore(block);
      save({ ...block, settings });
      void live.refresh();
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
  /** The settings panel gives its own look to every control inside it. Dialogs belong to the whole window. */
  function outside(node: HTMLElement) {
    document.body.append(node);
    return { destroy: () => node.remove() };
  }
</script>

<section class="my-3 grid gap-2.5" aria-label="Questions">
  <h3 class="m-0 text-md">Questions</h3>
  {#if questions.length > 1}<small class="block leading-[1.4]">Drag questions to change their order.</small>{/if}
  <ul class="m-0 grid list-none gap-1.5 p-0">
    {#each questions as q, i (q.id)}
      <li
        class={['flex items-center gap-1 rounded-lg border bg-panel', over === i ? 'border-accent' : 'border-line-soft']}
        draggable="true"
        ondragstart={(e) => {
          from = i;
          e.dataTransfer?.setData('text/plain', q.label);
        }}
        ondragover={(e) => {
          if (from < 0) return;
          e.preventDefault();
          over = i;
        }}
        ondragend={() => (from = over = -1)}
        ondrop={(e) => {
          e.preventDefault();
          e.stopPropagation();
          move(from, i);
          from = over = -1;
        }}
      >
        <button
          class="grid size-10 flex-none cursor-grab place-items-center border-0 bg-transparent p-0 text-muted"
          aria-label={'Move ' + q.label + ', question ' + (i + 1) + '. Use the up and down arrow keys.'}
          onkeydown={(e) => {
            const step = { ArrowUp: -1, ArrowDown: 1 }[e.key];
            if (!step) return;
            e.preventDefault();
            e.stopPropagation();
            move(i, i + step);
          }}
        >
          <span aria-hidden="true">⠿</span>
        </button>
        <button class="min-w-0 flex-1 border-0 bg-transparent px-1 py-2 text-left" aria-label={'Edit ' + q.label} onclick={() => edit(q)}>
          <span class="block truncate font-label">{q.label}</span>
          <span class="block text-sm text-muted">{questionKinds[q.kind].name}, {q.required ? 'required' : 'optional'}</span>
        </button>
      </li>
    {/each}
  </ul>
  <span class="sr-only" role="status">{said}</span>
  <Button disabled={questions.length >= maxQuestions} onclick={() => (dialog = 'add')}>Add question</Button>
</section>
<section class="my-3 grid gap-2.5" aria-label="Answers">
  <h3 class="m-0 text-md">Answers</h3>
  {#if !o.source}
    <Alert flush>Choose where answers go before you publish.</Alert>
    <Button variant="primary" onclick={() => (dialog = 'store')}>Set up answers</Button>
  {:else}
    <div class="flex items-start gap-2.5">
      <span class="text-ok-fg"><Icon name="lock" size={20} /></span>
      <span class="min-w-0 flex-1 wrap-anywhere"><b class="font-label">{place ? displayName(place) : o.source}</b>
        <span class="block text-sm text-muted">Only your team reads the answers. You find them under Answers.</span></span>
    </div>
    {#if homeless.length}
      <Alert tone="warn" flush>{homeless.length === 1 ? '1 question has' : homeless.length + ' questions have'} no place for answers yet.</Alert>
      <Button {busy} onclick={complete}>{homeless.length === 1 ? 'Add a field for it' : 'Add fields for them'}</Button>
    {/if}
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
    <Button variant="link" class="justify-self-start" onclick={() => (dialog = 'store')}>Change where answers go</Button>
  {/if}
  <label class="block">
    Button text<input class="block w-full" maxlength="40" placeholder="Send" value={o.submit ?? ''} onchange={(e) => patch({ submit: e.currentTarget.value.trim() || undefined })} />
  </label>
  <label class="block">
    Message after sending<input class="block w-full" maxlength="320" value={o.success ?? ''} onchange={(e) => patch({ success: e.currentTarget.value })} />
  </label>
  <label class="block">
    Consent text<input class="block w-full" maxlength="320" value={o.consent ?? ''} onchange={(e) => patch({ consent: e.currentTarget.value.trim() || undefined })} />
  </label>
  <small class="block leading-[1.4]">With a consent text, visitors must tick a box before sending.</small>
</section>

<div class="text-control [--button-radius:10px]" use:outside>
  {#if dialog === 'add'}
    <Dialog open title="Add a question" onclose={() => (dialog = '')}>
      <div class="grid gap-2.5 min-[480px]:grid-cols-2">
        {#each Object.entries(questionKinds) as [kind, { name, info }] (kind)}
          <button class="min-h-18 rounded-lg p-3.5 text-left" onclick={() => add(kind as QuestionKind)}>
            <b class="block font-label">{name}</b><span class="block text-sm text-muted">{info}</span>
          </button>
        {/each}
      </div>
      {#snippet footer()}<Button variant="link" onclick={() => (dialog = '')}>Cancel</Button>{/snippet}
    </Dialog>
  {:else if dialog === 'edit'}
    {@const known = questions.some((q) => q.id === draft.id)}
    <Dialog open title={known ? 'Edit question' : 'New question'} onclose={() => (dialog = '')}>
      <div class="grid gap-4">
        <Field label="Question" hint={questionKinds[draft.kind].name + '. ' + questionKinds[draft.kind].info + '.'}>
          {#snippet control(a)}<input {...a} class="w-full" maxlength="200" bind:value={draft.label} />{/snippet}
        </Field>
        {#if draft.kind === 'choice'}<Field label="Choices, one per line">
            {#snippet control(a)}<textarea {...a} class="w-full" rows="5" bind:value={choices}></textarea>{/snippet}
          </Field>{/if}
        <label class="flex items-center gap-2.5">
          <input type="checkbox" checked={!!draft.required} onchange={(e) => (draft.required = e.currentTarget.checked || undefined)} />Visitors must answer
        </label>
      </div>
      {#snippet footer()}
        {#if known && questions.length > 1}<Button
            variant="link"
            class="mr-auto text-danger-fg"
            onclick={() => {
              patch({ questions: questions.filter((q) => q.id !== draft.id) });
              dialog = '';
            }}>Remove question</Button>{/if}
        <Button variant="primary" disabled={!!problem} title={problem || undefined} onclick={finish}>Done</Button>
      {/snippet}
    </Dialog>
  {:else if dialog === 'store'}
    <AnswerStore {block} save={(settings) => save({ ...block, settings })} close={() => (dialog = '')} />
  {/if}
</div>
