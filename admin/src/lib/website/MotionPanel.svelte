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
  <label>
    {label} ({unit})<input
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

<h3>Animations</h3>
{#each list as m, i (i)}
  <section aria-label={'Animation ' + (i + 1)}>
    <p>{describe(m, visits)}</p>
    <label>
      Effect<select value={m.effect} onchange={(e) => setEffect(i, e.currentTarget.value as Effect)}>
        {#each Object.entries(effects) as [key, label] (key)}<option value={key}>{label}</option>{/each}
      </select>
    </label>
    <label>
      Starts when<select
        value={m.when}
        onchange={(e) => {
          const when = e.currentTarget.value as Motion['when'];
          patch(i, { when, delay: when === 'delay' ? 3000 : undefined });
        }}
      >
        {#each starts(m.effect) as key (key)}<option value={key}>{triggers[key]}</option>{/each}
      </select>
    </label>
    {#if directed.includes(m.effect)}<label>
        Direction<select
          value={m.side ?? 'up'}
          onchange={(e) => patch(i, { side: e.currentTarget.value as Motion['side'] })}
        >
          {#each Object.entries(sides) as [key, label] (key)}<option value={key}>{label}</option>{/each}
        </select>
      </label>{/if}
    {#if m.when !== 'scroll'}<label>
        Plays<select
          value={m.repeat}
          onchange={(e) => patch(i, { repeat: e.currentTarget.value as Motion['repeat'] })}
        >
          {#each Object.entries(repeats) as [key, label] (key)}<option value={key}>{label}</option>{/each}
        </select>
      </label>{/if}
    <details>
      <summary>Timing</summary>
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
      {#if m.when !== 'scroll' && !['count', 'float'].includes(m.effect)}<label class="check">
          <input
            type="checkbox"
            checked={!!(m.stagger ?? (m.effect === 'reveal' ? 120 : 0))}
            onchange={(e) => patch(i, { stagger: e.currentTarget.checked ? 120 : 0 })}
          />One part after another
        </label>{/if}
    </details>
    <details>
      <summary>Only if{m.rules ? ' (set)' : ''}</summary>
      <RuleFields value={m.rules} save={(rules) => patch(i, { rules })} {visits} {allow} />
    </details>
    <div class="line">
      <button onclick={() => play(m)}>Play</button>
      <button onclick={() => store(list.filter((_, k) => k !== i))}>Remove</button>
    </div>
  </section>
{:else}<small>This element does not move yet.</small>{/each}
{#if list.length < most}<button class="add" onclick={add}>Add animation</button>{/if}
<small>Visitors who ask their device for less motion see the finished page without movement.</small>
<hr />
<h3>Who sees this element</h3>
<p>{block.show ? 'Shown ' + (describeRules(block.show, visits) || 'to everyone') + '.' : 'Shown to everyone.'}</p>
<details>
  <summary>Show only if{block.show ? ' (set)' : ''}</summary>
  <RuleFields value={block.show} save={(show) => save({ ...block, show })} {visits} {allow} />
</details>
<small>
  A hidden element is still in the page source, so do not put private content in it. Try the conditions with Test
  flow.
</small>

<style>
  h3 {
    margin: 12px 0 8px;
    font-size: 15px;
  }
  section {
    border: 1px solid var(--border);
    border-radius: var(--radius-2);
    padding: 4px 12px 12px;
    margin: 0 0 12px;
  }
  p {
    margin: 8px 0;
  }
  label {
    display: block;
    margin: 12px 0;
  }
  select,
  input[type='number'] {
    display: block;
    width: 100%;
    box-sizing: border-box;
    margin-top: 6px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .check input {
    width: auto;
    margin: 0;
  }
  summary {
    cursor: pointer;
    padding: 8px 0;
  }
  .line {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }
  small {
    display: block;
    margin: 8px 0;
  }
</style>
