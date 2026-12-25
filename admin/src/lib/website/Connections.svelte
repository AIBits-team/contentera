<!-- The Connections view of Website Studio: tools for visits and ads, and the cookie banner that asks first. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import Icon from '../components/Icon.svelte';
  import type { IconName } from '../components/icons.ts';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import CodeTest from './CodeTest.svelte';
  import ConsentTest from './ConsentTest.svelte';
  import CustomCode from './CustomCode.svelte';
  import { contrast, defaults } from './catalog';
  import {
    asks,
    doubled,
    limits,
    nameOf,
    outside,
    readCode,
    reasons,
    serviceIds,
    services,
    signals,
    wording,
    type Banner,
    type Service
  } from './connections';
  import type { Site } from './site';
  import type { Snippet } from './snippets';

  let {
    site,
    id,
    change,
    open: show,
    trying = '',
    back
  }: {
    site: Site;
    /** Empty until the website is saved. */
    id: string;
    change: (edit: (s: Site) => void) => void;
    /** Opens an element in the editor. */
    open: (page: string, index: number, tab: 'Actions' | 'Code') => void;
    /** The path of the page to test right away, for someone who comes from the editor. */
    trying?: string;
    back: () => void;
  } = $props();
  const uid = $props.id();
  const icons: Record<Service, IconName> = {
    gtm: 'connect',
    ga: 'analytics',
    meta: 'publish',
    tiktok: 'publish',
    search: 'search'
  };
  let testing = $state<'' | 'banner' | 'code'>(untrack(() => (trying ? 'code' : ''))),
    snippet = $state<Snippet | null>(null),
    editing = $state<Service | null>(null),
    code = $state(''),
    wrong = $state(''),
    banner = $state<Banner | null>(null);
  const own = $derived(!!site.banner?.own);
  const asked = $derived(asks(site));
  const events = $derived(signals(site));
  const twice = $derived(doubled(site.connections).map(nameOf));
  const words = $derived(wording(site));
  const suggested = $derived(wording({ ...site, banner: undefined }));
  const theme = $derived({ ...defaults, ...site.theme });
  const current = $derived(editing && services[editing]);

  function open(id: Service) {
    editing = id;
    code = site.connections?.[id] ?? '';
    wrong = '';
  }
  function connect(e: SubmitEvent) {
    e.preventDefault();
    const id = editing!;
    try {
      const value = readCode(id, code);
      change((s) => (s.connections = { ...s.connections, [id]: value }));
      editing = null;
    } catch (e) {
      wrong = (e as Error).message;
    }
  }
  function disconnect() {
    const id = editing!;
    change((s) => delete s.connections?.[id]);
    editing = null;
  }
  function saveBanner(e: SubmitEvent) {
    e.preventDefault();
    const next = { ...banner };
    // Suggested words are not saved, so they follow the language and the connected services.
    for (const key of Object.keys(limits) as (keyof typeof limits)[])
      if (next[key]?.trim() === suggested[key]) delete next[key];
    change((s) => (s.banner = next));
    banner = null;
  }
  const panelClass = 'flex min-w-0 flex-col items-stretch rounded-lg bg-panel p-6 shadow-card @max-[900px]:p-4';
  const labelClass = 'block font-label';
  const fieldClass = 'mt-1.5 box-border block w-full font-normal';
  const noteClass = 'mt-1.5 block text-sm font-normal text-muted';
  const chipClass = 'rounded-[9px] px-3 py-2';
</script>

<div class="@container h-full overflow-auto bg-page text-md [--button-radius:980px] [--control-min:44px]">
  <div class="mx-auto flex max-w-shell flex-col gap-6 px-11 pt-9 pb-14 @max-[900px]:px-4 @max-[900px]:pt-6 @max-[900px]:pb-10">
    {#if testing === 'banner'}<ConsentTest {site} close={() => (testing = '')} />
    {:else if testing}
      <CodeTest
        {site}
        {id}
        first={trying || '/'}
        editor={!!trying}
        close={() => (trying ? back() : (testing = ''))}
        open={show}
        edit={(s) => {
          testing = '';
          snippet = { ...s };
        }}
      />
    {:else}
      <div>
        <h1 class="m-0 text-xl">Connections</h1>
        <p class="mx-0 mt-2 mb-0 text-body text-fg-2">Connect the tools you use to measure visits and ads, or add code from another provider.</p>
      </div>
      {#if twice.length}<Alert tone="warn" flush>
          <b>Visits may be counted twice.</b> If your Tag Manager already contains {new Intl.ListFormat('en', { type: 'disjunction' }).format(twice)}, remove it
          here or there.
        </Alert>{/if}
      <div class="grid grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)] items-start gap-5 @max-[900px]:grid-cols-1">
        <div class="grid min-w-0 gap-5">
        <section class={panelClass} aria-labelledby={uid + '-services'}>
          <h2 class="m-0 mb-3.5 text-lg" id={uid + '-services'}>Services</h2>
          {#each serviceIds as id (id)}
            {@const added = site.connections?.[id]}
            <div class="flex flex-wrap items-center gap-3.5 border-t border-line-soft py-4 @max-[900px]:gap-2.5">
              <span class="grid size-11 flex-none place-items-center rounded-md bg-page text-fg-2"><Icon name={icons[id]} size={22} /></span>
              <div class="min-w-0 flex-[1_1_110px] wrap-anywhere">
                <b class="font-label">{nameOf(id)}</b>
                <p class="m-0 text-sm text-muted">{added ?? services[id].what}</p>
              </div>
              {#if added}<span class="tag ok">Added</span>{/if}
              <button aria-label={(added ? 'Edit ' : 'Connect ') + nameOf(id)} onclick={() => open(id)}>
                {added ? 'Edit' : 'Connect'}
              </button>
            </div>
          {/each}
          <p class="m-0 border-t border-line-soft pt-4 text-sm text-muted">Changes reach visitors the next time you publish.</p>
        </section>
        <CustomCode {site} {change} open={show} test={() => (testing = 'code')} bind:editing={snippet} />
        </div>
        <div class="grid min-w-0 gap-5">
        {#if events.length}<section class={panelClass} aria-labelledby={uid + '-events'}>
            <h2 class="m-0 mb-2 text-lg" id={uid + '-events'}>Events</h2>
            <p class="mx-0 mt-0 mb-3.5">
              {outside(site).length ? 'Your services receive these from your website.' : 'Connect a service first. Then it receives these from your website.'}
            </p>
            {#each events as e (e.key)}
              <div class="flex flex-wrap items-center gap-3.5 border-t border-line-soft py-4 last:pb-0">
                <div class="min-w-0 flex-[1_1_110px] wrap-anywhere">
                  <b class="font-label">{e.name}</b>
                  <p class="m-0 text-sm text-muted">{e.note}</p>
                </div>
                <button aria-label={'Open ' + e.name} onclick={() => show(e.page, e.index, 'Actions')}>Open</button>
              </div>
            {/each}
          </section>{/if}
        <section class={panelClass} aria-labelledby={uid + '-banner'}>
          <div class="mb-2 flex items-center justify-between gap-2.5">
            <h2 class="m-0 text-lg" id={uid + '-banner'}>Cookie banner</h2>
            {#if !asked.length}<span class="tag">Not needed yet</span>
            {:else if own}<span class="tag warn">Your own</span>
            {:else}<span class="tag ok">On</span>{/if}
          </div>
          {#if !asked.length}<p class="m-0">It turns on by itself when you add a statistics or marketing tool.</p>
          {:else if own}
            <p class="mx-0 mt-0 mb-4">Contentera shows no banner. Your tools load right away, so your own banner must ask first.</p>
            <div><button onclick={() => (banner = { ...site.banner })}>Edit</button></div>
          {:else}
            <p class="mx-0 mt-0 mb-4">Visitors choose before statistics and marketing tools load. This includes your custom code.</p>
            <div
              class="rounded-md border border-line-soft p-4 wrap-anywhere"
              style:background={theme.paper}
              style:color={theme.ink}
            >
              <b class="text-control">{words.title}</b>
              <p class="mx-0 mt-1.5 mb-3 text-sm">{words.text}</p>
              <div
                class="flex flex-wrap gap-2 text-sm font-semibold"
                style:--chip={theme.accent}
                style:color={contrast(theme.accent, '#ffffff') >= 4.5 ? 'white' : 'black'}
              >
                <span class={[chipClass, 'bg-(--chip)']}>{words.accept}</span><span class={[chipClass, 'bg-(--chip)']}>{words.refuse}</span>
              </div>
            </div>
            <div class="mt-4 flex flex-wrap items-center gap-2">
              <button onclick={() => (banner = { ...site.banner })}>Edit banner</button>
              <Button variant="link" onclick={() => (testing = 'banner')}>Try it as a visitor</Button>
            </div>
          {/if}
        </section>
        </div>
      </div>
    {/if}
  </div>
</div>

{#if editing && current}
  <Dialog open title={current.name} onclose={() => (editing = null)}>
    <form id={uid + '-form'} onsubmit={connect} novalidate>
      <label class={labelClass}>
        {current.label}<input
          class={[fieldClass, wrong && 'border-danger-fg!']}
          autocomplete="off"
          spellcheck="false"
          placeholder={current.example}
          aria-invalid={!!wrong}
          aria-describedby={uid + '-note'}
          bind:value={code}
          oninput={() => (wrong = '')}
        />
      </label>
      {#if wrong}<p class="mt-1.5! text-sm text-danger-fg" role="alert" id={uid + '-note'}>{wrong}</p>
      {:else}<p class="mt-1.5! text-sm text-muted" id={uid + '-note'}>{current.where}</p>{/if}
      {#if !current.needs.length}
        <Alert flush>This only proves that the website is yours. It does not follow visitors, so it needs no permission.</Alert>
      {:else if !own}
        <p class="mt-4!">
          <b class="font-label">Loads after the visitor accepts</b>
          <span class="mt-1 block text-sm text-muted">
            {editing === 'gtm'
              ? 'It loads when the visitor accepts statistics, marketing or both.'
              : 'It loads when the visitor accepts ' + reasons(editing) + '.'}
          </span>
        </p>
      {/if}
      {#if editing === 'gtm'}
        <Alert flush>
          Google tags inside Tag Manager are told what the visitor chose. For other tags, set “Require additional
          consent” in Tag Manager.
        </Alert>
      {/if}
    </form>
    {#snippet footer()}
      {#if site.connections?.[editing!]}<Button variant="danger" class="mr-auto" onclick={disconnect}>Remove</Button>{/if}
      <Button variant="link" onclick={() => (editing = null)}>Cancel</Button>
      <Button variant="primary" type="submit" form={uid + '-form'}>{site.connections?.[editing!] ? 'Save' : 'Connect'}</Button>
    {/snippet}
  </Dialog>
{/if}

{#if banner}
  {@const own = !!banner.own}
  <Dialog open title="Edit cookie banner" onclose={() => (banner = null)}>
    <form id={uid + '-words'} class="grid gap-4" onsubmit={saveBanner}>
      {#if !own}
        <label class={labelClass}>
          Title<input
            class={fieldClass}
            maxlength={limits.title}
            value={banner.title ?? suggested.title}
            oninput={(e) => (banner!.title = e.currentTarget.value)}
          />
        </label>
        <label class={labelClass}>
          Text<textarea
            class={fieldClass}
            rows="3"
            maxlength={limits.text}
            value={banner.text ?? suggested.text}
            oninput={(e) => (banner!.text = e.currentTarget.value)}></textarea>
        </label>
        <div class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,180px),1fr))] gap-4">
          <label class={labelClass}>
            Accept button<input
              class={fieldClass}
              maxlength={limits.accept}
              value={banner.accept ?? suggested.accept}
              oninput={(e) => (banner!.accept = e.currentTarget.value)}
            />
          </label>
          <label class={labelClass}>
            Refuse button<input
              class={fieldClass}
              maxlength={limits.refuse}
              value={banner.refuse ?? suggested.refuse}
              oninput={(e) => (banner!.refuse = e.currentTarget.value)}
            />
          </label>
          <label class={labelClass}>
            Position<select
              class={fieldClass}
              value={banner.corner ? 'corner' : 'bar'}
              onchange={(e) => (banner!.corner = e.currentTarget.value === 'corner' || undefined)}
            >
              <option value="bar">Bottom, full width</option><option value="corner">Bottom corner</option>
            </select>
          </label>
          <label class={labelClass}>
            Privacy page<select
              class={fieldClass}
              value={banner.privacy ?? ''}
              onchange={(e) => (banner!.privacy = e.currentTarget.value || undefined)}
            >
              <option value="">None</option>
              {#each site.pages as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
            </select>
          </label>
        </div>
        <span class={noteClass}>Both buttons look the same, so refusing is as easy as accepting. Colors come from your theme.</span>
      {/if}
      <label class={['flex gap-3', !own && 'border-t border-line-soft pt-4']}>
        <input
          class="size-5 flex-none"
          type="checkbox"
          checked={own}
          onchange={(e) => (banner!.own = e.currentTarget.checked || undefined)}
        />
        <span>I use another cookie banner<small class="block text-sm text-muted">For example, one inside Tag Manager.</small></span>
      </label>
      {#if own}<Alert tone="warn" flush>
          Tools load before anyone accepts. In many countries, Vietnam included, visitors must agree first.
        </Alert>{/if}
    </form>
    {#snippet footer()}
      <Button variant="link" onclick={() => (banner = null)}>Cancel</Button>
      <Button variant="primary" type="submit" form={uid + '-words'}>Save</Button>
    {/snippet}
  </Dialog>
{/if}
