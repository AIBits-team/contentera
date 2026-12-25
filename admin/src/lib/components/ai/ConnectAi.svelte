<!--
  Connect an AI step by step: paste any key or choose a provider, check it, choose models, done.
  Nothing is stored before the last step.
-->
<script lang="ts">
  import {
    amount, changeAi, connectAi, PLAN_USAGE, prices, setModels, size, tryAi, whose, type Choice, type Connection, type Tried, type Way
  } from '#lib/ai-models.ts';
  import { noSignIn, signIn, type Returned } from '#lib/ai-sign-in.ts';
  import { ApiError } from '#lib/api/index.ts';
  import { describeError } from '#lib/api/errors.ts';
  import { Alert, Button, Dialog, Field, Spinner } from '#lib/components/kit/index.ts';
  import Icon from '#lib/components/Icon.svelte';
  import KeysOff from './KeysOff.svelte';
  import ProviderList from './ProviderList.svelte';

  interface Props {
    /** Go straight to this provider. */
    start?: Choice;
    /** The person is back from signing in at a provider. */
    back?: Returned;
    keys: boolean;
    secretManager: boolean;
    /** Models of the Ollama that was found next to the server. */
    found: number;
    /** The model that answers now when nobody chose. */
    first?: string;
    onclose: () => void;
    ondone: (c: Connection) => void;
  }

  let { start, back, keys, secretManager, found, first, onclose, ondone }: Props = $props();

  let step = $state<'choose' | 'sign' | 'way' | 'busy' | 'models' | 'done'>('choose');
  let choice = $state.raw<Choice>();
  let key = $state('');
  let address = $state('');
  let name = $state('');
  let failed = $state('');
  let refused = $state(false);

  let way: Way = {};
  /** After a sign-in it is stored already; the last step only changes it. */
  let made = $state.raw<Connection>();
  let tried = $state.raw<Tried>();
  let chosen = $state<string[]>([]);
  let answers = $state('');
  let limit = $state('50');
  let search = $state('');
  let saving = $state(false);
  /** Which check is the latest; an answer to an older one is ignored. */
  let turn = 0;

  const known = $derived(whose(key));
  const called = $derived(tried?.name ?? choice?.name ?? known ?? 'the AI');
  const paid = $derived(tried?.billing === 'per_token');
  const SHOWN = 40;
  const matching = $derived.by(() => {
    const words = search.trim().toLowerCase();
    const all = tried?.models ?? [];
    if (words) return all.filter((m) => `${m.name} ${m.model}`.toLowerCase().includes(words));
    // The proposed ones first.
    return [...all].sort((a, b) => Number(tried!.chosen.includes(b.model)) - Number(tried!.chosen.includes(a.model)));
  });

  function choose(c: Choice) {
    choice = c;
    failed = '';
    refused = false;
    if (c.id === 'ollama' && found) void check({ provider: 'ollama' });
    else step = c.signIn && !noSignIn(c.id) ? 'sign' : 'way';
  }

  function home() {
    turn += 1;
    made = undefined;
    choice = undefined;
    tried = undefined;
    failed = '';
    refused = false;
    key = '';
    step = 'choose';
  }

  async function leave() {
    saving = true;
    failed = '';
    try {
      // The page goes away now, so the button stays busy.
      await signIn(choice!.id);
    } catch (e) {
      failed = describeError(e);
      saving = false;
    }
  }

  async function arrive(from: Returned) {
    const mine = ++turn;
    choice = from.choice;
    step = 'busy';
    try {
      const c = await from.finish();
      ondone(c);
      if (mine !== turn) return;
      made = c;
      chosen = c.models.filter((m) => m.enabled).map((m) => m.model);
      tried = { provider: c.provider, name: c.name, address: c.address, billing: c.billing, models: c.models, chosen };
      answers = c.models.find((m) => m.default)?.model ?? '';
      step = 'models';
    } catch (e) {
      if (mine !== turn) return;
      failed = describeError(e);
      step = 'sign';
    }
  }

  async function check(next: Way) {
    const mine = ++turn;
    const from = step;
    way = next;
    failed = '';
    step = 'busy';
    try {
      const answer = await tryAi(next);
      if (mine !== turn) return;
      tried = answer;
      chosen = [...answer.chosen];
      answers = first ? '' : (answer.chosen[0] ?? '');
      search = '';
      step = 'models';
    } catch (e) {
      if (mine !== turn) return;
      refused = e instanceof ApiError && e.code === 'ai_key_refused';
      failed = describeError(e);
      step = choice ? 'way' : from;
    }
  }

  function pick(model: string, on: boolean) {
    chosen = on ? [...chosen, model] : chosen.filter((m) => m !== model);
    if (!chosen.includes(answers)) answers = first ? '' : (chosen[0] ?? '');
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    const c = choice;
    void check({
      ...(c && { provider: c.id }),
      ...(key.trim() && { key: key.trim() }),
      ...(c && !c.site && address.trim() && { address: address.trim() }),
      ...(c?.id === 'custom' && name.trim() && { name: name.trim() })
    });
  }

  async function finish(event: SubmitEvent) {
    event.preventDefault();
    saving = true;
    failed = '';
    try {
      const answering = chosen.includes(answers) ? answers : undefined;
      const most = paid && limit.trim() ? amount(limit) : undefined;
      let c: Connection;
      if (made) {
        if (paid) await changeAi(made.id, { monthly_limit: most ?? null });
        c = await setModels(made.id, made.models.map((m) => ({ model: m.model, enabled: chosen.includes(m.model) })), answering);
      } else {
        c = await connectAi({ ...way, models: chosen, ...(answering && { default: answering }), ...(most && { monthly_limit: most }) });
      }
      key = '';
      way = {};
      step = 'done';
      ondone(c);
    } catch (e) {
      failed = describeError(e);
    } finally {
      saving = false;
    }
  }

  const title = $derived(
    step === 'choose' ? 'Connect AI'
      : step === 'busy' ? `Checking ${called}`
      : step === 'models' ? 'Choose your models'
      : step === 'done' ? `${called} is connected`
      : refused ? `${called} did not accept the key`
      : choice?.id === 'custom' ? 'Connect another platform' : `Connect ${called}`
  );

  // svelte-ignore state_referenced_locally
  if (back) void arrive(back);
  else if (start) choose(start);
</script>

{#snippet outside(label: string, url: string)}
  <Button href={url} target="_blank" rel="noopener noreferrer">{label} <Icon name="external" size={18} /></Button>
{/snippet}

<Dialog open {title} {onclose} testid="connect-ai">
  {#if step === 'choose'}
    <div class="grid gap-4.5">
      {#if keys}
        <form id="connect-ai" class="grid gap-3" onsubmit={submit}>
          <Field label="Paste a key" hint="Contentera recognizes who it is from." error={failed || null}>
            {#snippet control(a)}
              <input {...a} type="password" autocomplete="off" spellcheck="false" placeholder="Any key, from any provider" bind:value={key} />
            {/snippet}
          </Field>
          {#if known}
            <div class="flex flex-wrap items-center gap-3 rounded-md bg-ok-bg px-4 py-3 text-ok-fg" role="status">
              <span class="flex min-w-40 flex-1 items-center gap-2.5 font-medium [--color-icon-accent:currentColor]"><Icon name="check-circle" /> This key is from {known}</span>
              <Button type="submit" variant="primary">Check and connect</Button>
            </div>
          {:else if key.trim().length >= 12}
            <p class="m-0 text-sm text-muted" role="status">This key does not say who it is from. Choose the provider below.</p>
          {/if}
        </form>
      {:else}
        <KeysOff />
      {/if}
      <div>
        <h3 class="mx-0 mt-0 mb-3 text-control font-label">{keys ? 'Or choose a provider' : 'Choose a provider'}</h3>
        <ProviderList {keys} {found} onchoose={choose} />
      </div>
    </div>
  {:else if step === 'sign' && choice?.signIn}
    <div class="grid gap-4.5">
      {#if failed}<Alert tone="warn" flush>{failed}</Alert>{/if}
      <p class="m-0">{choice.signIn.text}</p>
      <ul class="m-0 grid list-none gap-3 p-0">
        {#each choice.signIn.facts as fact (fact)}
          <li class="flex gap-2.5"><span class="text-ok-fg [--color-icon-accent:currentColor]"><Icon name="check-circle" /></span><span>{fact}</span></li>
        {/each}
      </ul>
      <p class="m-0 text-sm text-muted">{choice.signIn.note}</p>
      {#if choice.site}<p class="m-0"><Button variant="link" class="px-0!" onclick={() => { failed = ''; step = 'way'; }}>Paste a key instead</Button></p>{/if}
    </div>
  {:else if step === 'way' && choice}
    <form id="connect-ai" class="grid gap-4.5" onsubmit={submit}>
      {#if failed}
        <Alert tone="warn" flush>
          {#if refused}It may be incomplete, deleted or from another account. Nothing was stored.{:else}{failed}. Nothing was stored.{/if}
        </Alert>
      {/if}
      {#if choice.site}
        {#if !refused}
          <div class="grid justify-items-start gap-2.5">
            <b class="font-label">1. Create a key</b>
            <span class="text-muted">Open {choice.site.name}, sign in, and create a key named Contentera.</span>
            {@render outside(`Open ${choice.site.name}`, choice.site.url)}
          </div>
        {/if}
        <Field label={refused ? 'Paste the key again' : '2. Paste the key'} hint={refused ? `Copy it with the button in ${choice.site.name}, so that nothing is missing.` : undefined}>
          {#snippet control(a)}<input {...a} type="password" autocomplete="off" spellcheck="false" required bind:value={key} />{/snippet}
        </Field>
        {#if !refused}
          <p class="m-0 flex gap-2.5 rounded-md bg-page px-4 py-3.5 text-sm text-muted">
            <Icon name="info" />
            <span>Contentera stores the key encrypted{secretManager ? ' in its Secret Manager' : ''}. Nobody can read it here again, not even you.</span>
          </p>
          {#if choice.id === 'anthropic'}
            <p class="m-0 text-sm text-muted">A Claude Pro or Max plan does not work here: Anthropic allows only keys in other apps. You pay Anthropic for what you use.</p>
          {/if}
        {/if}
      {:else if choice.id === 'ollama'}
        <Field label="Address" hint="Leave empty when Ollama runs on the same computer as Contentera.">
          {#snippet control(a)}<input {...a} type="text" inputmode="url" autocomplete="off" spellcheck="false" placeholder="http://192.168.1.20:11434" bind:value={address} />{/snippet}
        </Field>
      {:else}
        <Field label="Name">
          {#snippet control(a)}<input {...a} type="text" autocomplete="off" maxlength="80" placeholder="Office server" bind:value={name} />{/snippet}
        </Field>
        <Field label="Address" hint="The provider calls it base URL or API endpoint. Contentera works out the rest." required>
          {#snippet control(a)}<input {...a} type="text" inputmode="url" autocomplete="off" spellcheck="false" placeholder="https://ai.example.com/v1" bind:value={address} />{/snippet}
        </Field>
        {#if keys}
          <Field label="Key" hint="Leave empty if the service has none.">
            {#snippet control(a)}<input {...a} type="password" autocomplete="off" spellcheck="false" bind:value={key} />{/snippet}
          </Field>
        {/if}
        <p class="m-0 flex gap-2.5 rounded-md bg-page px-4 py-3.5 text-sm text-muted">
          <Icon name="info" />
          <span>Works with services that follow the OpenAI or Claude format, such as Mistral, Groq, DeepSeek, xAI, LiteLLM, vLLM and LM Studio.</span>
        </p>
      {/if}
    </form>
  {:else if step === 'busy'}
    <div class="py-4"><Spinner label="Checking the connection and finding your models" /></div>
  {:else if step === 'models' && tried}
    <form id="connect-ai" class="grid gap-4.5" onsubmit={finish}>
      <p class="m-0 text-muted">
        Found {tried.models.length} {tried.models.length === 1 ? 'model' : 'models'}. Contentera picked the ones that work best for the Assistant.
      </p>
      {#if tried.models.length > 8}
        <Field label="Find a model">
          {#snippet control(a)}<input {...a} type="search" autocomplete="off" bind:value={search} />{/snippet}
        </Field>
      {/if}
      <fieldset class="m-0 min-w-0 border-0 p-0">
        <legend class="sr-only">Models to use</legend>
        <div class="flex justify-between gap-3 pb-2.5 text-sm text-muted" aria-hidden="true">
          <span>Model</span><span>{paid ? 'Price for 1M tokens, in / out' : 'Price'}</span>
        </div>
        {#each matching.slice(0, SHOWN) as m (m.model)}
          <label class="flex min-h-15 cursor-pointer items-center gap-3 border-t border-line-soft py-2 font-normal">
            <input type="checkbox" class="flex-none" checked={chosen.includes(m.model)} onchange={(e) => pick(m.model, e.currentTarget.checked)} />
            <span class="min-w-0 flex-1 wrap-anywhere">
              <span class="block text-field font-medium">{m.name}</span>
              <span class="mt-0.5 block text-sm text-muted">
                {tried.billing === 'plan' ? m.model : paid && !m.price ? 'Price not known. Add it later in Edit prices.' : m.context_tokens ? `Can read ${size(m.context_tokens)} tokens` : m.model}
              </span>
            </span>
            <span class="text-right text-control text-muted tabular-nums">{prices(m, tried.billing)}</span>
          </label>
        {/each}
        {#if matching.length > SHOWN}<p class="mt-3 mb-0 text-sm text-muted">{matching.length - SHOWN} more. Search to find them.</p>{/if}
        {#if !matching.length}<p class="mt-3 mb-0 text-sm text-muted">No model has this name.</p>{/if}
      </fieldset>
      <Field label="Answer with this one first" hint="People can choose another one in the Assistant.">
        {#snippet control(a)}
          <select {...a} bind:value={answers}>
            {#if first}<option value="">{first}, as now</option>{/if}
            {#each tried!.models.filter((m) => chosen.includes(m.model)) as m (m.model)}<option value={m.model}>{m.name}</option>{/each}
          </select>
        {/snippet}
      </Field>
      {#if paid}
        <Field label="Stop at this amount each month, in US dollars" hint="Leave empty for no limit. This page shows a notice at 80%.">
          {#snippet control(a)}<input {...a} type="text" inputmode="decimal" autocomplete="off" bind:value={limit} />{/snippet}
        </Field>
      {/if}
      {#if failed}<Alert tone="danger" flush>{failed}</Alert>{/if}
    </form>
  {:else if step === 'done'}
    <p class="m-0 flex items-start gap-3.5 text-muted" role="status">
      <span class="text-ok-fg [--color-icon-accent:currentColor]"><Icon name="check-circle" size={28} /></span>
      <span>
        {chosen.length} {chosen.length === 1 ? 'model is' : 'models are'} ready in the Assistant.
        {#if paid && limit.trim()}It stops at ${amount(limit)} each month.{/if}
        {#if tried?.billing === 'plan'}
          You're using your ChatGPT plan: what the Assistant does for you counts against it. <a href={PLAN_USAGE} target="_blank" rel="noopener noreferrer">Manage usage</a>
        {/if}
      </span>
    </p>
  {/if}

  {#snippet footer()}
    {#if step === 'sign' && choice}
      <Button variant="link" disabled={saving} onclick={home}>Back</Button>
      <Button variant="primary" busy={saving} onclick={leave}>{choice.id === 'chatgpt' ? 'Continue with ChatGPT' : `Sign in with ${choice.name}`}</Button>
    {:else if step === 'way'}
      <Button variant="link" onclick={home}>Back</Button>
      {#if refused && choice?.site}{@render outside(`Open ${choice.site.name}`, choice.site.url)}{/if}
      <Button type="submit" form="connect-ai" variant="primary" disabled={choice?.site ? !key.trim() : choice?.id === 'custom' && !address.trim()}>
        {refused ? 'Check again' : 'Check and connect'}
      </Button>
    {:else if step === 'busy'}
      <Button onclick={home}>Cancel</Button>
    {:else if step === 'models'}
      {#if !made}<Button variant="link" disabled={saving} onclick={home}>Back</Button>{/if}
      <Button type="submit" form="connect-ai" variant="primary" busy={saving} disabled={!chosen.length}>Finish</Button>
    {:else if step === 'done'}
      <Button variant="link" onclick={home}>Connect another</Button>
      <Button href="/agent" variant="primary">Open Assistant</Button>
    {:else}
      <Button onclick={onclose}>Cancel</Button>
    {/if}
  {/snippet}
</Dialog>
