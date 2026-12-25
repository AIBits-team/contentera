<!--
  The component kit page: every kit component with a live example and when to use it. New screens
  start here; a component that is not on this page is not part of the kit.
-->
<script lang="ts">
  import {
    Alert,
    Avatar,
    Badge,
    Button,
    Card,
    DataTable,
    Dialog,
    Divider,
    Drawer,
    EmptyState,
    Field,
    Icon,
    IconButton,
    ListRow,
    PageHeader,
    Segmented,
    Slider,
    Spinner,
    Textarea,
    TextInput,
    ThemeToggle,
    toasts,
    type Column,
    type SegmentedItem
  } from '#lib/components/kit/index.ts';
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

  let favourite = $state(true);
  const layers = [
    'Hero', 'Tabs', 'Accordion', 'Modal', 'Contact', 'Countdown', 'Collection list', 'Search',
    'Filters', 'Pagination', 'Articles', 'Newsletter', 'Footer', 'Gallery', 'Pricing', 'Testimonials',
    'Team', 'FAQ', 'Blog list', 'Case studies', 'Locations', 'Jobs', 'Press', 'Sitemap'
  ];
  let tool = $state('design');
  const tools: SegmentedItem[] = [
    { id: 'design', label: 'Design' },
    { id: 'layout', label: 'Layout', icon: 'template' },
    { id: 'widgets', label: 'Widgets' }
  ];
  let headingSize = $state(38);
  let drawerOpen = $state(false);
  let startDrawerOpen = $state(false);
  let lockedOpen = $state(false);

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

<nav class="card" aria-label="Kit contents">
  <ul class="m-0 flex list-none flex-wrap gap-x-4 gap-y-2 p-0">
    {#each ['Tokens', 'Icon', 'Button', 'IconButton', 'Segmented', 'Field', 'TextInput', 'Slider', 'Alert', 'Toast', 'Dialog', 'Drawer', 'DataTable', 'EmptyState', 'Badge', 'Card', 'Divider', 'ListRow', 'Avatar', 'Spinner', 'PageHeader', 'Registry', 'Accessibility'] as s (s)}
      <li><a href="#kit-{s.toLowerCase()}">{s}</a></li>
    {/each}
  </ul>
</nav>

<section class="my-8" id="kit-tokens" aria-labelledby="kit-tokens-h">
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

<section class="my-8" id="kit-icon" aria-labelledby="kit-icon-h">
  <h2 id="kit-icon-h">Icon</h2>
  <p>
    The only icons in the admin, drawn on a 24 px grid. They are decorative unless <code>label</code> gives one:
    the button or link then carries the words or an <code>aria-label</code>. <code>active</code> gives the filled
    version for the current navigation item.
  </p>
  <ul class="grid list-none grid-cols-[repeat(auto-fill,minmax(11rem,1fr))] gap-2 p-0">
    {#each icons as name (name)}
      <li class="flex items-center gap-2"><Icon {name} /><code>{name}</code></li>
    {/each}
  </ul>
  <p class="mt-3">
    An icon that carries meaning takes a <code>label</code>: <Icon name="warning" label="Warning" size={16} /> is announced as an image named "Warning".
  </p>
</section>

<section class="my-8" id="kit-button" aria-labelledby="kit-button-h">
  <h2 id="kit-button-h">Button</h2>
  <p>
    One primary action per area. <code>danger</code> only for actions that destroy data, and always behind a
    confirmation. Give <code>href</code> for navigation, so it renders a real link.
  </p>
  <div class="actions mt-3">
    <Button variant="primary" onclick={fakeSave} {busy}>Save</Button>
    <Button>Cancel</Button>
    <Button variant="danger" onclick={() => (confirmOpen = true)}>Delete…</Button>
    <Button variant="link">Show details</Button>
    <Button size="sm">Small</Button>
    <Button href="#kit-button" variant="primary">A link</Button>
    <Button disabled>Disabled</Button>
  </div>
</section>

<section class="my-8" id="kit-iconbutton" aria-labelledby="kit-iconbutton-h">
  <h2 id="kit-iconbutton-h">IconButton</h2>
  <p>
    A square button with an icon and no visible label, so <code>label</code> is the accessible name and is never
    shown. Pass <code>pressed</code> for a toggle: it sets <code>aria-pressed</code> and draws a border and a fill,
    not colour alone.
  </p>
  <div class="actions mt-3">
    <IconButton icon="undo" label="Undo" />
    <IconButton icon="more" label="More" />
    <IconButton icon="search" label="Search" variant="flat" />
    <IconButton icon="star" label="Favourite" pressed={favourite} onclick={() => (favourite = !favourite)} />
  </div>
</section>

<section class="my-8" id="kit-segmented" aria-labelledby="kit-segmented-h">
  <h2 id="kit-segmented-h">Segmented</h2>
  <p>
    A few mutually exclusive tools in one pill. The group takes its name from <code>label</code>, each button exposes
    <code>aria-pressed</code>, and the selected one is a raised tab with link text.
  </p>
  <div class="mt-3">
    <Segmented label="Studio tools" items={tools} bind:value={tool} />
  </div>
</section>

<section class="my-8" id="kit-field" aria-labelledby="kit-field-h">
  <h2 id="kit-field-h">Field</h2>
  <p>
    Wraps any control with its label, hint and error. The <code>control</code> snippet gets the id and ARIA attributes
    to spread on the input, so the error is read out with it.
  </p>
  <div class="mt-3 grid max-w-96 gap-4">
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

<section class="my-8" id="kit-textinput" aria-labelledby="kit-textinput-h">
  <h2 id="kit-textinput-h">TextInput and Textarea</h2>
  <p>
    The label is always visible; a placeholder is never the label. Both build on Field, so the hint and the error are
    read out with the control and the field text is 16 px, which stops iOS zooming on focus.
  </p>
  <div class="mt-3 grid max-w-96 gap-4">
    <TextInput label="Website name" hint="Shown in the header." />
    <TextInput label="Website URL" type="url" error="Enter a full URL, starting with https." />
    <Textarea label="Summary" rows={4} />
  </div>
</section>

<section class="my-8" id="kit-slider" aria-labelledby="kit-slider-h">
  <h2 id="kit-slider-h">Slider</h2>
  <p>
    A range control with its value beside the label. Arrow keys, Home and End work as the browser provides them. Pair
    it with a number field when the value has to be exact.
  </p>
  <div class="mt-3">
    <Slider label="Heading size" min={24} max={144} bind:value={headingSize} />
  </div>
</section>

<section class="my-8" id="kit-alert" aria-labelledby="kit-alert-h">
  <h2 id="kit-alert-h">Alert</h2>
  <p>
    A message that belongs to the page or form. <code>danger</code> and <code>warn</code> are announced at once.
    Say what happened and what to do next.
  </p>
  <div class="mt-3 grid gap-2 [&_.banner]:m-0">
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

<section class="my-8" id="kit-toast" aria-labelledby="kit-toast-h">
  <h2 id="kit-toast-h">Toast</h2>
  <p>
    A short confirmation after an action, from anywhere: <code>toasts.ok('Saved.')</code>. Errors stay until
    dismissed. Use an Alert instead when the message must not be missed or belongs to a form.
  </p>
  <div class="actions mt-3">
    <Button onclick={() => toasts.push('Schema reloaded.')}>Info</Button>
    <Button onclick={() => toasts.ok('Token created.')}>Success</Button>
    <Button onclick={() => toasts.push('Rate limit is close.', { tone: 'warn' })}>Warning</Button>
    <Button onclick={() => toasts.error('Could not reach the server.')}>Error</Button>
  </div>
</section>

<section class="my-8" id="kit-dialog" aria-labelledby="kit-dialog-h">
  <h2 id="kit-dialog-h">Dialog and ConfirmDialog</h2>
  <p>
    Modal, on the native <code>&lt;dialog&gt;</code>: focus stays inside and returns afterwards, Escape closes it.
    <code>ConfirmDialog</code> asks a yes or no question; with <code>danger</code>, focus starts on Cancel.
    <code>description</code> is wired with <code>aria-describedby</code>, and <code>dismissible={false}</code> keeps the
    dialog open until an action runs.
  </p>
  <div class="actions mt-3">
    <Button onclick={() => (dialogOpen = true)}>Open a dialog</Button>
    <Button variant="danger" onclick={() => (confirmOpen = true)}>Open a confirmation</Button>
    <Button onclick={() => (lockedOpen = true)}>Open a dialog that cannot be dismissed</Button>
  </div>
  <Dialog
    open={dialogOpen}
    title="Rename collection"
    description="The new name shows in the sidebar and in every list."
    onclose={() => (dialogOpen = false)}
  >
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
  <Dialog
    open={lockedOpen}
    title="Publishing"
    description="Publishing replaces the published version of this page."
    dismissible={false}
    onclose={() => (lockedOpen = false)}
  >
    <p>Escape and the close button stay off until an action runs.</p>
    {#snippet footer()}
      <Button variant="primary" onclick={() => (lockedOpen = false)}>Publish</Button>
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

<section class="my-8" id="kit-datatable" aria-labelledby="kit-datatable-h">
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
  <div class="mt-3">
    <DataTable caption="Loading example" {columns} rows={[]} rowKey={(r: Row) => r.id} loading />
  </div>
</section>

<section class="my-8" id="kit-emptystate" aria-labelledby="kit-emptystate-h">
  <h2 id="kit-emptystate-h">EmptyState</h2>
  <p>What a list shows before it has anything: say what is missing and offer the next step.</p>
  <EmptyState title="No API tokens yet" description="Tokens let scripts and other apps use the API as a role.">
    {#snippet action()}<Button variant="primary">Create a token</Button>{/snippet}
  </EmptyState>
</section>

<section class="my-8" id="kit-badge" aria-labelledby="kit-badge-h">
  <h2 id="kit-badge-h">Badge</h2>
  <p>
    A short status. The words carry the meaning; colour only supports them. <code>icon</code> puts a 16 px icon before
    the text, so a tone never stands alone.
  </p>
  <div class="actions mt-3">
    <Badge>neutral</Badge>
    <Badge tone="ok">published</Badge>
    <Badge tone="warn">pending review</Badge>
    <Badge tone="danger">rejected</Badge>
    <Badge tone="info">agent</Badge>
    <Badge tone="ok" icon="check-circle">Published</Badge>
    <Badge tone="warn" icon="warning">Needs review</Badge>
  </div>
</section>

<section class="my-8" id="kit-spinner" aria-labelledby="kit-spinner-h">
  <h2 id="kit-spinner-h">Spinner</h2>
  <p>For waits under a few seconds. Always has a text alternative; buttons show it through <code>busy</code>.</p>
  <div class="actions mt-3"><Spinner /> <Spinner size="sm" label="Saving" /></div>
</section>

<section class="my-8" id="kit-pageheader" aria-labelledby="kit-pageheader-h">
  <h2 id="kit-pageheader-h">PageHeader</h2>
  <p>Each screen starts with one: the page's only <code>&lt;h1&gt;</code>, a line of context, and its actions.</p>
</section>

<section class="my-8" id="kit-card" aria-labelledby="kit-card-h">
  <h2 id="kit-card-h">Card</h2>
  <p>
    A panel on the page. A static card keeps its heading a real <code>h2</code> and takes an action in the header; an
    interactive card is one button with one accessible name, so nothing interactive goes inside it.
  </p>
  <div class="mt-3 grid gap-6 sm:grid-cols-2">
    <Card title="Needs your review">
      {#snippet action()}<Button variant="link">View all</Button>{/snippet}
      <p class="m-0">Three change sets are waiting.</p>
    </Card>
    <Card title="Forma Studio" interactive onclick={() => toasts.push('Opened Forma Studio.')}>
      <p class="m-0">5 pages</p>
    </Card>
  </div>
</section>

<section class="my-8" id="kit-divider" aria-labelledby="kit-divider-h">
  <h2 id="kit-divider-h">Divider</h2>
  <p>
    A hairline between groups, or an empty spacer block, both on the 4 px scale. Decorative by default: set
    <code>decorative={false}</code> when the divider separates labelled groups.
  </p>
  <div class="mt-3 max-w-96">
    <p class="m-0">Content above</p>
    <Divider />
    <p class="m-0">Content below</p>
  </div>
</section>

<section class="my-8" id="kit-listrow" aria-labelledby="kit-listrow-h">
  <h2 id="kit-listrow-h">ListRow</h2>
  <p>
    A full-width row that is one control: leading chip, title, subtitle, then a chevron or a badge. The chevron is
    decorative and nudges on hover. Give <code>href</code> for navigation.
  </p>
  <div class="mt-3 max-w-96 rounded-lg bg-panel px-6 shadow-card">
    <ListRow title="Add reading time to articles" subtitle="Copy Helper · 12 min ago">
      {#snippet leading()}<Avatar icon="spark" tone="item" />{/snippet}
    </ListRow>
    <ListRow title="Publish Spring launch" subtitle="Linh · Yesterday" trailing="badge">
      {#snippet leading()}<Avatar initials="ML" />{/snippet}
      {#snippet badge()}<Badge tone="warn">Needs review</Badge>{/snippet}
    </ListRow>
  </div>
</section>

<section class="my-8" id="kit-avatar" aria-labelledby="kit-avatar-h">
  <h2 id="kit-avatar-h">Avatar</h2>
  <p>
    Initials on an accent tint for a person, an icon on the selected fill for an item. Decorative when the name is
    written next to it; give <code>label</code> when it stands alone.
  </p>
  <div class="actions mt-3">
    <Avatar initials="AN" />
    <Avatar initials="ML" />
    <Avatar icon="collections" tone="item" label="Collections" />
  </div>
</section>

<section class="my-8" id="kit-drawer" aria-labelledby="kit-drawer-h">
  <h2 id="kit-drawer-h">Drawer</h2>
  <p>
    A side panel for detail that keeps the page visible: the page behind is inert, the content scrolls, and the title
    and the actions stay in place. <code>side="start"</code> is for navigation and pickers.
  </p>
  <div class="actions mt-3">
    <Button onclick={() => (drawerOpen = true)}>Open a drawer</Button>
    <Button onclick={() => (startDrawerOpen = true)}>Open a start drawer</Button>
  </div>
  <Drawer open={drawerOpen} title="Layers" description="19 sections on this page." onclose={() => (drawerOpen = false)}>
    <ul class="m-0 list-none p-0">
      {#each layers as layer (layer)}
        <li class="border-b border-line-soft py-3">{layer}</li>
      {/each}
    </ul>
    {#snippet actions()}
      <Button variant="link" onclick={() => (drawerOpen = false)}>Close</Button>
      <Button variant="primary" onclick={() => (drawerOpen = false)}>Save</Button>
    {/snippet}
  </Drawer>
  <Drawer open={startDrawerOpen} title="Add a relation" side="start" onclose={() => (startDrawerOpen = false)}>
    <p>Choose articles to link from this page.</p>
  </Drawer>
</section>

<section class="my-8" id="kit-registry" aria-labelledby="kit-registry-h">
  <h2 id="kit-registry-h">Design system registry</h2>
  <p>
    The kit implements the 14 components of the design system registry
    (<code>contentera-ui-design-system/ui_kits/app/components/definitions.json</code>). The registry's names differ in
    a few places; this is the mapping.
  </p>
  <div class="table-wrap mt-3">
    <table class="data">
      <caption class="sr-only">Registry names and their admin equivalents</caption>
      <thead>
        <tr><th scope="col">Registry</th><th scope="col">Admin</th><th scope="col">Note</th></tr>
      </thead>
      <tbody>
        <tr><td>button secondary</td><td>Button <code>default</code></td><td></td></tr>
        <tr><td>button flat</td><td>Button <code>link</code></td><td></td></tr>
        <tr><td>button primary, danger</td><td>Button <code>primary</code>, <code>danger</code></td><td>same names</td></tr>
        <tr><td>pill neutral, safe, risk</td><td>Badge <code>neutral</code>, <code>ok</code>, <code>warn</code></td><td>Badge also has <code>danger</code> and <code>info</code></td></tr>
        <tr><td>dialog small, medium, large</td><td>Dialog <code>sm</code>, <code>md</code>, <code>lg</code></td><td>384, 520 and 768 px; the registry's large is 680 px</td></tr>
        <tr><td>icon</td><td>Icon</td><td>an empty <code>label</code> means decorative</td></tr>
        <tr><td>segmented</td><td>Segmented</td><td>44 px buttons; the registry's prototype uses 36 px</td></tr>
      </tbody>
    </table>
  </div>
</section>

<section class="my-8" id="kit-accessibility" aria-labelledby="kit-accessibility-h">
  <h2 id="kit-accessibility-h">Accessibility baseline</h2>
  <ul>
    <li>Every control has a visible label (Field) or an <code>aria-label</code> for icon buttons.</li>
    <li>Focus is always visible (blue outline) and the order follows the page.</li>
    <li>Text meets WCAG AA contrast in both themes; colour never carries meaning alone.</li>
    <li>Errors are tied to their field with <code>aria-describedby</code> and <code>aria-invalid</code>.</li>
    <li>Status changes are announced: Alert, Toast and Spinner use live regions.</li>
    <li>Motion stops with the system's reduced-motion setting.</li>
    <li>"Skip to content" is the first stop; Escape closes dialogs and the mobile menu.</li>
  </ul>
</section>
