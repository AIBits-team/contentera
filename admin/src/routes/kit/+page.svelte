<!--
  The component kit page: every kit component with a live example and when to use it. New screens
  start here; a component that is not on this page is not part of the kit.
-->
<script lang="ts">
  import {
    Alert,
    Badge,
    Button,
    DataTable,
    Dialog,
    EmptyState,
    Field,
    PageHeader,
    Spinner,
    ThemeToggle,
    toasts,
    type Column
  } from '#lib/components/kit/index.ts';
  import Icon from '#lib/components/Icon.svelte';
  import { ICONS, type IconName } from '#lib/components/icons.ts';
  import ConfirmDialog from '#lib/components/ConfirmDialog.svelte';

  /** The names in theme.css, by what they are for. `panel` gives `bg-panel`, `text-panel`, `border-panel`. */
  const colours = {
    Surfaces: ['page', 'panel', 'row', 'line', 'line-soft', 'selected'],
    Text: ['fg', 'fg-2', 'muted', 'link'],
    Accent: ['accent', 'accent-active', 'on-accent', 'icon-accent'],
    'Black hero and navy': ['ink', 'ink-text', 'ink-muted', 'ink-chip', 'ink-line', 'navy', 'navy-text'],
    Status: ['ok-bg', 'ok-fg', 'warn-bg', 'warn-fg', 'danger', 'danger-bg', 'danger-fg'],
    Charts: ['chart-1', 'chart-2', 'chart-3', 'chart-4', 'chart-low', 'chart-quiet']
  };
  // Whole class names, because Tailwind finds them by reading the source.
  const type = [
    ['text-hero font-semibold tracking-hero', 'The black hero'],
    ['text-xl font-semibold tracking-heading', 'Page title, h1'],
    ['text-lg font-semibold tracking-heading', 'Panel title, h2'],
    ['text-card font-semibold tracking-heading', 'Card title, h3'],
    ['text-body', 'Running text'],
    ['text-field', 'Inside a field'],
    ['text-md', 'Rows and tables'],
    ['text-control font-medium', 'Buttons and labels'],
    ['text-sm text-muted', 'Captions'],
    ['text-xs font-label', 'Badges']
  ];
  const shapes = [
    ['rounded-xs', 'Key hints'],
    ['rounded-sm', 'Small parts'],
    ['rounded-md', 'Fields'],
    ['rounded-lg shadow-card', 'Panels'],
    ['rounded-xl shadow-raised', 'Dialogs'],
    ['rounded-2xl', 'The black hero'],
    ['rounded-pill', 'Buttons, search']
  ];
  const widths = [
    ['xs', '540px', 'The header drops extras'],
    ['sm', '640px', 'Phone spacing below this'],
    ['md', '800px', 'The storyboard stacks below this'],
    ['lg', '1000px', 'The sidebar and Studio rails close below this'],
    ['xl', '1080px', 'The dashboard has two columns from here']
  ];
  const icons = Object.keys(ICONS) as IconName[];
  const spaces = [1, 2, 3, 4, 5, 6, 8, 12];

  let name = $state('');
  let slug = $state('my-article');
  const slugError = $derived(/^[a-z0-9-]+$/.test(slug) ? null : 'Use lower-case letters, digits and dashes.');

  let dialogOpen = $state(false);
  let confirmOpen = $state(false);
  let busy = $state(false);
  let alertShown = $state(true);

  interface Row {
    id: number;
    name: string;
    status: 'published' | 'draft' | 'archived';
    views: number;
  }
  const rows: Row[] = [
    { id: 1, name: 'Hello world', status: 'published', views: 1204 },
    { id: 2, name: 'Draft notes', status: 'draft', views: 0 },
    { id: 3, name: 'Old launch post', status: 'archived', views: 87 }
  ];
  const columns: Column[] = [
    { key: 'name', label: 'Name' },
    { key: 'status', label: 'Status' },
    { key: 'views', label: 'Views', align: 'end' },
    { key: 'actions', label: 'Actions', hideLabel: true, align: 'end' }
  ];
  const tone = { published: 'ok', draft: 'warn', archived: 'neutral' } as const;

  function fakeSave() {
    busy = true;
    setTimeout(() => {
      busy = false;
      toasts.ok('Saved.');
    }, 800);
  }
</script>

<svelte:head><title>Component kit · Contentera admin</title></svelte:head>

<PageHeader
  title="Component kit"
  description="The building blocks of every admin screen. Use these instead of one-off markup, so screens look and behave the same, in both themes, with a keyboard and a screen reader."
>
  {#snippet actions()}<ThemeToggle />{/snippet}
</PageHeader>

<nav class="toc card" aria-label="Kit contents">
  <ul>
    {#each ['Tokens', 'Icon', 'Button', 'Field', 'Alert', 'Toast', 'Dialog', 'DataTable', 'EmptyState', 'Badge', 'Spinner', 'PageHeader', 'Accessibility'] as s (s)}
      <li><a href="#kit-{s.toLowerCase()}">{s}</a></li>
    {/each}
  </ul>
</nav>

<section id="kit-tokens" aria-labelledby="kit-tokens-h">
  <h2 id="kit-tokens-h">Tokens</h2>
  <p>
    The admin is styled with Tailwind classes, and <code>lib/styles/theme.css</code> decides which exist: only the
    colours, sizes and shapes on this page. Every colour is a <code>light-dark()</code> pair, so a class is right in
    both themes. Spacing is a 4 px grid: <code>p-6</code> is 24 px.
  </p>
  <div class="mt-6 grid gap-6" data-testid="kit-swatches">
    {#each Object.entries(colours) as [group, names] (group)}
      <div>
        <h3 class="text-control!">{group}</h3>
        <ul class="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))] gap-3 p-0">
          {#each names as c (c)}
            <li class="flex items-center gap-2">
              <span class="size-8 flex-none rounded-sm border border-line" style="background: var(--color-{c})"></span>
              <code>{c}</code>
            </li>
          {/each}
        </ul>
      </div>
    {/each}
  </div>
  <h3 class="mt-8!">Type</h3>
  <ul class="m-0 grid list-none gap-3 rounded-lg bg-panel p-6 shadow-card">
    {#each type as [classes, use] (use)}
      <li class="flex flex-wrap items-baseline justify-between gap-x-6 gap-y-1 border-b border-line-soft pb-3 last:border-b-0 last:pb-0">
        <span class={classes}>{use}</span><code class="text-muted">{classes}</code>
      </li>
    {/each}
  </ul>
  <h3 class="mt-8!">Shape and depth</h3>
  <ul class="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(11rem,1fr))] gap-5 p-0">
    {#each shapes as [classes, use] (use)}
      <li><div class={['grid h-20 place-items-center border border-line-soft bg-panel text-sm', classes]}>{use}</div>
        <code class="text-muted">{classes}</code></li>
    {/each}
  </ul>
  <h3 class="mt-8!">Spacing</h3>
  <ul class="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))] gap-3 p-0">
    {#each spaces as n (n)}
      <li class="flex items-center gap-2">
        <span class="h-3 rounded-xs bg-accent" style="width: calc(var(--spacing) * {n})"></span><code>{n} = {n * 4} px</code>
      </li>
    {/each}
  </ul>
  <h3 class="mt-8!">Screen widths</h3>
  <p>Styles without a prefix are for phones. A prefix adds to them from that width up: <code>lg:grid-cols-2</code>.</p>
  <ul class="m-0 grid list-none gap-2 p-0 text-md">
    {#each widths as [name, from, use] (name)}
      <li><code class="inline-block w-24">{name} {from}</code>{use}</li>
    {/each}
  </ul>
</section>

<section id="kit-icon" aria-labelledby="kit-icon-h">
  <h2 id="kit-icon-h">Icon</h2>
  <p>
    The only icons in the admin, drawn on a 24 px grid. They are decorative: the button or link carries the words or
    an <code>aria-label</code>. <code>active</code> gives the filled version for the current navigation item.
  </p>
  <ul class="icons">
    {#each icons as name (name)}
      <li><Icon {name} /><code>{name}</code></li>
    {/each}
  </ul>
</section>

<section id="kit-button" aria-labelledby="kit-button-h">
  <h2 id="kit-button-h">Button</h2>
  <p>
    One primary action per area. <code>danger</code> only for actions that destroy data, and always behind a
    confirmation. Give <code>href</code> for navigation, so it renders a real link.
  </p>
  <div class="demo actions">
    <Button variant="primary" onclick={fakeSave} {busy}>Save</Button>
    <Button>Cancel</Button>
    <Button variant="danger" onclick={() => (confirmOpen = true)}>Delete…</Button>
    <Button variant="link">Show details</Button>
    <Button size="sm">Small</Button>
    <Button href="#kit-button" variant="primary">A link</Button>
    <Button disabled>Disabled</Button>
  </div>
</section>

<section id="kit-field" aria-labelledby="kit-field-h">
  <h2 id="kit-field-h">Field</h2>
  <p>
    Wraps any control with its label, hint and error. The <code>control</code> snippet gets the id and ARIA attributes
    to spread on the input, so the error is read out with it.
  </p>
  <div class="demo form">
    <Field label="Name" hint="Shown to editors in lists." required>
      {#snippet control(a)}<input {...a} bind:value={name} />{/snippet}
    </Field>
    <Field label="Slug" error={slugError}>
      {#snippet control(a)}<input {...a} bind:value={slug} />{/snippet}
    </Field>
    <Field label="Status">
      {#snippet control(a)}
        <select {...a}><option>Draft</option><option>Published</option></select>
      {/snippet}
    </Field>
  </div>
</section>

<section id="kit-alert" aria-labelledby="kit-alert-h">
  <h2 id="kit-alert-h">Alert</h2>
  <p>
    A message that belongs to the page or form. <code>danger</code> and <code>warn</code> are announced at once.
    Say what happened and what to do next.
  </p>
  <div class="demo stack">
    <Alert>Changes made by agents wait for review before they apply.</Alert>
    <Alert tone="ok">The collection was created.</Alert>
    <Alert tone="warn" title="Schema changed">Another user changed this collection. Reload to see their changes.</Alert>
    {#if alertShown}
      <Alert tone="danger" title="Could not save" ondismiss={() => (alertShown = false)}>
        <p>The server rejected the slug: it is already taken.</p>
      </Alert>
    {:else}
      <Button size="sm" onclick={() => (alertShown = true)}>Show the error again</Button>
    {/if}
  </div>
</section>

<section id="kit-toast" aria-labelledby="kit-toast-h">
  <h2 id="kit-toast-h">Toast</h2>
  <p>
    A short confirmation after an action, from anywhere: <code>toasts.ok('Saved.')</code>. Errors stay until
    dismissed. Use an Alert instead when the message must not be missed or belongs to a form.
  </p>
  <div class="demo actions">
    <Button onclick={() => toasts.push('Schema reloaded.')}>Info</Button>
    <Button onclick={() => toasts.ok('Token created.')}>Success</Button>
    <Button onclick={() => toasts.push('Rate limit is close.', { tone: 'warn' })}>Warning</Button>
    <Button onclick={() => toasts.error('Could not reach the server.')}>Error</Button>
  </div>
</section>

<section id="kit-dialog" aria-labelledby="kit-dialog-h">
  <h2 id="kit-dialog-h">Dialog and ConfirmDialog</h2>
  <p>
    Modal, on the native <code>&lt;dialog&gt;</code>: focus stays inside and returns afterwards, Escape closes it.
    <code>ConfirmDialog</code> asks a yes or no question; with <code>danger</code>, focus starts on Cancel.
  </p>
  <div class="demo actions">
    <Button onclick={() => (dialogOpen = true)}>Open a dialog</Button>
    <Button variant="danger" onclick={() => (confirmOpen = true)}>Open a confirmation</Button>
  </div>
  <Dialog open={dialogOpen} title="Rename collection" onclose={() => (dialogOpen = false)}>
    <Field label="New name">
      {#snippet control(a)}<input {...a} value="article" />{/snippet}
    </Field>
    {#snippet footer()}
      <Button onclick={() => (dialogOpen = false)}>Cancel</Button>
      <Button
        variant="primary"
        onclick={() => {
          dialogOpen = false;
          toasts.ok('Renamed.');
        }}>Rename</Button
      >
    {/snippet}
  </Dialog>
  <ConfirmDialog
    open={confirmOpen}
    title="Delete this article?"
    confirmLabel="Delete"
    danger
    onconfirm={() => {
      confirmOpen = false;
      toasts.ok('Deleted (not really, this is the kit page).');
    }}
    oncancel={() => (confirmOpen = false)}
  >
    <p>It goes to the activity log and can be restored from there.</p>
  </ConfirmDialog>
</section>

<section id="kit-datatable" aria-labelledby="kit-datatable-h">
  <h2 id="kit-datatable-h">DataTable</h2>
  <p>
    Lists of records. The caption names the table for screen readers; the <code>cell</code> snippet renders links,
    badges and row actions. Wide tables scroll sideways on small screens.
  </p>
  <DataTable caption="Articles" showCaption {columns} {rows} rowKey={(r) => r.id} testid="kit-table">
    {#snippet cell(row, col)}
      {#if col.key === 'status'}
        <Badge tone={tone[row.status]}>{row.status}</Badge>
      {:else if col.key === 'views'}
        {row.views.toLocaleString()}
      {:else if col.key === 'actions'}
        <Button size="sm" aria-label="Edit {row.name}">Edit</Button>
      {:else}
        {row.name}
      {/if}
    {/snippet}
  </DataTable>
  <div class="demo">
    <DataTable caption="Loading example" {columns} rows={[]} rowKey={(r: Row) => r.id} loading />
  </div>
</section>

<section id="kit-emptystate" aria-labelledby="kit-emptystate-h">
  <h2 id="kit-emptystate-h">EmptyState</h2>
  <p>What a list shows before it has anything: say what is missing and offer the next step.</p>
  <EmptyState title="No API tokens yet" description="Tokens let scripts and other apps use the API as a role.">
    {#snippet action()}<Button variant="primary">Create a token</Button>{/snippet}
  </EmptyState>
</section>

<section id="kit-badge" aria-labelledby="kit-badge-h">
  <h2 id="kit-badge-h">Badge</h2>
  <p>A short status. The words carry the meaning; colour only supports them.</p>
  <div class="demo actions">
    <Badge>neutral</Badge>
    <Badge tone="ok">published</Badge>
    <Badge tone="warn">pending review</Badge>
    <Badge tone="danger">rejected</Badge>
    <Badge tone="info">agent</Badge>
  </div>
</section>

<section id="kit-spinner" aria-labelledby="kit-spinner-h">
  <h2 id="kit-spinner-h">Spinner</h2>
  <p>For waits under a few seconds. Always has a text alternative; buttons show it through <code>busy</code>.</p>
  <div class="demo actions"><Spinner /> <Spinner size="sm" label="Saving" /></div>
</section>

<section id="kit-pageheader" aria-labelledby="kit-pageheader-h">
  <h2 id="kit-pageheader-h">PageHeader</h2>
  <p>Each screen starts with one: the page's only <code>&lt;h1&gt;</code>, a line of context, and its actions.</p>
</section>

<section id="kit-accessibility" aria-labelledby="kit-accessibility-h">
  <h2 id="kit-accessibility-h">Accessibility baseline</h2>
  <ul>
    <li>Every control has a visible label (Field) or an <code>aria-label</code> for icon buttons.</li>
    <li>Focus is always visible (<code>--focus</code> outline) and the order follows the page.</li>
    <li>Text meets WCAG AA contrast in both themes; colour never carries meaning alone.</li>
    <li>Errors are tied to their field with <code>aria-describedby</code> and <code>aria-invalid</code>.</li>
    <li>Status changes are announced: Alert, Toast and Spinner use live regions.</li>
    <li>Motion stops with the system's reduced-motion setting.</li>
    <li>"Skip to content" is the first stop; Escape closes dialogs and the mobile menu.</li>
  </ul>
</section>

<style>
  section {
    margin: var(--space-6) 0;
  }
  .toc ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
  }
  .demo {
    margin-top: var(--space-3);
  }
  .form {
    display: grid;
    gap: var(--space-4);
    max-width: 24rem;
  }
  .stack {
    display: grid;
    gap: var(--space-2);
  }
  .stack :global(.banner) {
    margin: 0;
  }
  .icons {
    list-style: none;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(11rem, 1fr));
    gap: var(--space-2);
  }
  .icons li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
</style>
