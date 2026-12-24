<!-- "Set up answers": where the answers of one form are kept. -->
<script lang="ts">
  import { displayName } from '#lib/collection-name.ts';
  import Dialog from '../components/kit/Dialog.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Badge from '../components/kit/Badge.svelte';
  import Button from '../components/kit/Button.svelte';
  import Field from '../components/kit/Field.svelte';
  import Icon from '../components/Icon.svelte';
  import { api } from '../api';
  import { auth } from '../stores/auth.svelte.ts';
  import { live } from '../stores/live.svelte.ts';
  import { createStore, fitting, letVisitorsSend } from './answers';
  import { library } from '../studio/media';
  import { fontLibrary } from './fontset';
  import { fieldsOf, formSpec, stateField } from './form';
  import { message } from './publishing';
  import { collection, type Block } from './site';
  let { block, save, close }: { block: Block; save: (settings: Block['settings']) => void; close: () => void } = $props();
  let way = $state<'create' | 'mine'>('create'),
    source = $state(''),
    fields = $state<Record<string, string>>({}),
    busy = $state(false),
    error = $state('');
  const questions = $derived(formSpec(block).questions);
  const schema = api.getSchema().then((s) => s.collections);
  const facts = $derived([
    'Visitors can send answers, but cannot read them.',
    'Spam protection is on. Visitors do not solve puzzles.',
    'Answers are kept until you delete them.'
  ]);
  const ready = $derived(way === 'create' || (!!source && questions.every((q) => fields[q.id])));
  const radio = 'flex cursor-pointer items-start gap-3 rounded-lg border border-line-soft p-3.5 has-checked:border-accent has-checked:bg-selected';
  async function submit() {
    busy = true;
    error = '';
    try {
      if (way === 'create') save(await createStore(block));
      else {
        const known = (await schema).find((c) => c.name === source);
        const settings = {
          ...block.settings,
          source,
          questions: questions.map((q) => ({ ...q, field: fields[q.id] })),
          tracked: known?.fields.some((f) => f.name === stateField) || undefined
        };
        const spec = formSpec({ ...block, settings });
        if (new Set(Object.values(fields)).size < questions.length) throw Error('Two questions use the same field. Choose another field for one of them.');
        if (spec.consent && !known?.fields.some((f) => f.name === 'consent'))
          throw Error('This form asks for consent. Add a yes or no field named "consent" to the collection first.');
        await letVisitorsSend(source, fieldsOf(spec), spec.tracked);
        save(settings);
      }
      void live.refresh();
      close();
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog open title="Set up answers" onclose={close}>
  <div class="grid gap-4">
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
    {#if !auth.isAdmin}<p class="m-0">Ask an administrator to set up answers for this form.</p>
    {:else}
      <fieldset class="m-0 grid min-w-0 gap-2.5 border-0 p-0">
        <legend class="sr-only">Where answers go</legend>
        <label class={radio}>
          <input class="mt-1" type="radio" name="store" value="create" bind:group={way} />
          <span><b class="font-label">Create a collection for me</b> <Badge tone="ok">Recommended</Badge><br />
            <span class="text-sm text-fg-2">{block.kind} answers, with a field for each question.</span></span>
        </label>
        <label class={radio}>
          <input class="mt-1" type="radio" name="store" value="mine" bind:group={way} />
          <span><b class="font-label">Use a collection I have</b><br />
            <span class="text-sm text-fg-2">Connect each question to a field.</span></span>
        </label>
      </fieldset>
      {#if way === 'mine'}
        {#await schema then list}
          {@const free = fitting(list.find((c) => c.name === source))}
          <Field label="Collection">
            {#snippet control(a)}<select {...a} class="w-full" bind:value={source} onchange={() => (fields = Object.fromEntries(questions.map((q) => [q.id, fitting(list.find((c) => c.name === source)).find((f) => f === q.id) ?? ''])))}>
                <option value="">Choose a collection</option>
                {#each list.filter((c) => ![collection, library, fontLibrary].includes(c.name)) as c (c.name)}<option value={c.name}>{displayName(c)}</option>{/each}
              </select>{/snippet}
          </Field>
          {#if source}{#each questions as q (q.id)}<Field label={'Field for “' + q.label + '”'}>
                {#snippet control(a)}<select {...a} class="w-full" bind:value={fields[q.id]}>
                    <option value="">Choose a field</option>{#each free as f (f)}<option>{f}</option>{/each}
                  </select>{/snippet}
              </Field>{/each}{/if}
        {:catch}<Alert tone="danger" flush>The collections could not be loaded. Close this window and try again.</Alert>{/await}
      {/if}
      <ul class="m-0 grid list-none gap-2.5 p-0">
        {#each facts as fact (fact)}<li class="flex items-start gap-2.5"><span class="text-ok-fg"><Icon name="check-circle" size={20} /></span>{fact}</li>{/each}
      </ul>
    {/if}
  </div>
  {#snippet footer()}
    <Button variant="link" onclick={close}>Cancel</Button>
    {#if auth.isAdmin}<Button variant="primary" {busy} disabled={!ready} onclick={submit}>{way === 'create' ? 'Create collection' : 'Use this collection'}</Button>{/if}
  {/snippet}
</Dialog>
