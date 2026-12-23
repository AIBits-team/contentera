<script lang="ts">
  import RuleFields from './RuleFields.svelte';
  import { standard } from './animate';
  import type { Block } from './site';
  import {
    describe,
    describeRules,
    directed,
    effects,
    limits,
    measured,
    most,
    newMotion,
    repeats,
    sides,
    starts,
    triggers,
    type Effect,
    type Motion
  } from './motion';
  let {
    block,
    save,
    play,
    visits,
    allow
  }: {
    block: Block;
    save: (b: Block) => void;
    play: (m: Motion) => void;
    visits: boolean;
    allow: (on: boolean) => void;
  } = $props();
  const list = $derived(block.motions ?? []);
  function store(motions: Motion[]) {
    save({ ...block, motions: motions.length ? motions : undefined });
  }
  function patch(i: number, change: Partial<Motion>) {
    const next = { ...list[i], ...change };
    store(list.map((m, k) => (k === i ? next : m)));
    // The result is easier to judge than its description.
    if (!('rules' in change) && !('repeat' in change)) play(next);
  }
  function setEffect(i: number, effect: Effect) {
    const { when, repeat, rules } = list[i];
    const allowed = starts(effect);
    const next: Motion = {
      effect,
      when: allowed.includes(when) ? when : allowed[0],
      repeat,
      ...(directed.includes(effect) ? { side: 'up' as const } : {}),
      ...(rules ? { rules } : {})
    };
    store(list.map((m, k) => (k === i ? next : m)));
    play(next);
  }
  function add() {
    const next = newMotion(block.kind);
    store([...list, next]);
    play(next);
  }
</script>

{#snippet amount(i: number, key: 'time' | 'delay' | 'distance' | 'stagger', label: string, usual: number, unit: string)}
  {@const scale = unit === 'seconds' ? 1000 : 1}
  <label class="mx-0 my-3 block">
    {label} ({unit})<input class="mt-1.5 box-border block w-full"
      type="number"
      min={limits[key][0] / scale}
      max={limits[key][1] / scale}
      step={scale === 1000 ? 0.1 : 1}
      value={(list[i][key] ?? usual) / scale}
      onchange={(e) => {
        const [min, max] = limits[key];
        const n = Math.round(Number(e.currentTarget.value) * scale);
        const value = Math.min(max, Math.max(min, Number.isFinite(n) ? n : usual));
        e.currentTarget.value = String(value / scale);
        patch(i, { [key]: value === usual ? undefined : value });
      }}
    />
  </label>
{/snippet}

<h3 class="mx-0 mt-3 mb-2 text-md">Animations</h3>
{#each list as m, i (i)}
  <section class="mb-3 rounded-md border border-line px-3 pt-1 pb-3" aria-label={'Animation ' + (i + 1)}>
    <p class="mx-0 my-2">{describe(m, visits)}</p>
    <label class="mx-0 my-3 block">
      Effect<select class="mt-1.5 box-border block w-full" value={m.effect} onchange={(e) => setEffect(i, e.currentTarget.value as Effect)}>
        {#each Object.entries(effects) as [key, label] (key)}<option value={key}>{label}</option>{/each}
      </select>
    </label>
    <label class="mx-0 my-3 block">
      Starts when<select class="mt-1.5 box-border block w-full"
        value={m.when}
        onchange={(e) => {
          const when = e.currentTarget.value as Motion['when'];
          patch(i, { when, delay: when === 'delay' ? 3000 : undefined });
        }}
      >
        {#each starts(m.effect) as key (key)}<option value={key}>{triggers[key]}</option>{/each}
      </select>
    </label>
    {#if directed.includes(m.effect)}<label class="mx-0 my-3 block">
        Direction<select class="mt-1.5 box-border block w-full"
          value={m.side ?? 'up'}
          onchange={(e) => patch(i, { side: e.currentTarget.value as Motion['side'] })}
        >
          {#each Object.entries(sides) as [key, label] (key)}<option value={key}>{label}</option>{/each}
        </select>
      </label>{/if}
    {#if m.when !== 'scroll'}<label class="mx-0 my-3 block">
        Plays<select class="mt-1.5 box-border block w-full"
          value={m.repeat}
          onchange={(e) => patch(i, { repeat: e.currentTarget.value as Motion['repeat'] })}
        >
          {#each Object.entries(repeats) as [key, label] (key)}<option value={key}>{label}</option>{/each}
        </select>
      </label>{/if}
    <details>
      <summary class="cursor-pointer px-0 py-2">Timing</summary>
      {#if m.when !== 'scroll'}
        {@render amount(i, 'time', 'Duration', standard(m.effect).time, 'seconds')}
        {@render amount(i, 'delay', m.when === 'delay' ? 'Starts after' : 'Delay', 0, 'seconds')}
      {/if}
      {#if measured.includes(m.effect)}{@render amount(
          i,
          'distance',
          m.effect === 'zoom' || m.effect === 'focus' ? 'Strength' : 'Distance',
          standard(m.effect).distance,
          'px'
        )}{/if}
      {#if m.when !== 'scroll' && !['count', 'float'].includes(m.effect)}<label class="mx-0 my-3 flex items-center gap-2">
          <input class="m-0 w-auto"
            type="checkbox"
            checked={!!(m.stagger ?? (m.effect === 'reveal' ? 120 : 0))}
            onchange={(e) => patch(i, { stagger: e.currentTarget.checked ? 120 : 0 })}
          />One part after another
        </label>{/if}
    </details>
    <details>
      <summary class="cursor-pointer px-0 py-2">Only if{m.rules ? ' (set)' : ''}</summary>
      <RuleFields value={m.rules} save={(rules) => patch(i, { rules })} {visits} {allow} />
    </details>
    <div class="mt-2 flex gap-2">
      <button onclick={() => play(m)}>Play</button>
      <button onclick={() => store(list.filter((_, k) => k !== i))}>Remove</button>
    </div>
  </section>
{:else}<small class="my-2 block">This element does not move yet.</small>{/each}
{#if list.length < most}<button class="add" onclick={add}>Add animation</button>{/if}
<small class="my-2 block">Visitors who ask their device for less motion see the finished page without movement.</small>
<hr />
<h3 class="mx-0 mt-3 mb-2 text-md">Who sees this element</h3>
<p class="mx-0 my-2">{block.show ? 'Shown ' + (describeRules(block.show, visits) || 'to everyone') + '.' : 'Shown to everyone.'}</p>
<details>
  <summary class="cursor-pointer px-0 py-2">Show only if{block.show ? ' (set)' : ''}</summary>
  <RuleFields value={block.show} save={(show) => save({ ...block, show })} {visits} {allow} />
</details>
<small class="my-2 block">
  A hidden element is still in the page source, so do not put private content in it. Try the conditions with Test
  flow.
</small>
