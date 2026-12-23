<script lang="ts">
  import { actionsFor, parseActions, type Action, type Target } from './buttons';
  import type { Block, WebPage } from './site';
  let {
    block,
    page,
    pages,
    save
  }: {
    block: Block;
    page: WebPage;
    pages: WebPage[];
    save: (buttons?: Action[]) => void;
  } = $props();
  const names: Record<Target, string> = {
    page: 'A page on this site',
    section: 'A section on this page',
    web: 'A web address',
    email: 'An email address',
    phone: 'A phone number'
  };
  const hints = { web: 'https://', email: 'name@company.com', phone: '+1 555 010 0000' };
  // Edits wait here until they are complete, so a half-typed address never reaches the page.
  let items = $derived<Action[]>(
    actionsFor(block, page).map(({ label, kind, to, outline }) => ({
      label,
      kind,
      to,
      ...(outline ? { outline } : {})
    }))
  );
  let problem = $state('');
  const others = $derived(pages.filter((p) => p.id !== page.id));
  const sections = $derived(page.blocks.filter((b) => b.nodeId && b.nodeId !== block.nodeId));
  function commit(next: Action[]) {
    items = next;
    try {
      save(parseActions(next));
      problem = '';
    } catch (e) {
      problem = e instanceof Error ? e.message : 'Check this button.';
    }
  }
  function patch(i: number, delta: Partial<Action>) {
    commit(items.map((a, j) => (i === j ? { ...a, ...delta } : a)));
  }
  function first(kind: Target) {
    return kind === 'page' ? (others[0]?.id ?? '') : kind === 'section' ? (sections[0]?.nodeId ?? '') : '';
  }
  function add() {
    const kind: Target = others.length ? 'page' : 'web';
    const label = kind === 'page' ? others[0].name.slice(0, 60) : 'Learn more';
    commit([...items, { label, kind, to: first(kind), ...(items.length ? { outline: true as const } : {}) }]);
  }
</script>

<fieldset class="mx-0 my-3 min-w-0 border-0 p-0">
  <legend class="p-0 font-semibold">Buttons</legend>
  {#if !block.buttons && items.length}<small class="my-2 block">These come from the page’s links. Edit one to set your own.</small>{/if}
  {#each items as a, i (i)}
    <div class="py-2 [border-block-end:1px_solid_var(--color-line-soft)]">
      <label class="mx-0 my-2 block">
        Button {i + 1} label<input class="block w-full"
          maxlength="60"
          value={a.label}
          onchange={(e) => patch(i, { label: e.currentTarget.value })}
        />
      </label>
      <label class="mx-0 my-2 block">
        Opens<select class="block w-full min-w-0"
          value={a.kind}
          onchange={(e) => {
            const kind = e.currentTarget.value as Target;
            patch(i, { kind, to: first(kind) });
          }}
        >
          {#each Object.entries(names) as [kind, name] (kind)}<option value={kind}>{name}</option>{/each}
        </select>
      </label>
      {#if a.kind === 'page' || a.kind === 'section'}
        <label class="mx-0 my-2 block">
          {a.kind === 'page' ? 'Page' : 'Section'}<select class="block w-full min-w-0"
            value={a.to}
            onchange={(e) => patch(i, { to: e.currentTarget.value })}
          >
            {#if a.kind === 'page'}{#each others as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
            {:else}{#each sections as b (b.nodeId)}<option value={b.nodeId}>
                  {b.kind} · {b.heading.slice(0, 30)}
                </option>{/each}{/if}
          </select>
        </label>
      {:else}
        <label class="mx-0 my-2 block">
          {a.kind === 'web' ? 'Address' : a.kind === 'email' ? 'Email' : 'Phone'}<input class="block w-full min-w-0 [&:not([type=checkbox]):not([type=radio]):not([type=file]):not([type=range])]:min-w-0"
            type={a.kind === 'web' ? 'url' : a.kind === 'email' ? 'email' : 'tel'}
            placeholder={hints[a.kind]}
            value={a.to}
            onchange={(e) => patch(i, { to: e.currentTarget.value })}
          />
        </label>
      {/if}
      <label class="mx-0 my-2 flex items-center gap-2">
        <input class="block w-auto min-w-0"
          type="checkbox"
          checked={!!a.outline}
          onchange={(e) => patch(i, { outline: e.currentTarget.checked || undefined })}
        />Outline style
      </label>
      <button class="mt-1.5" onclick={() => commit(items.filter((_, j) => j !== i))}>Remove button {i + 1}</button>
    </div>
  {/each}
  {#if problem}<p class="mx-0 my-2 text-sm text-danger-fg" role="alert">{problem} The page keeps the last working version.</p>{/if}
  <button class="mt-1.5" disabled={items.length >= 3} onclick={add}>Add button</button>
  {#if block.buttons && block.kind !== 'Button'}<button class="mt-1.5"
      onclick={() => {
        problem = '';
        save();
      }}
    >
      Use page links
    </button>{/if}
</fieldset>
