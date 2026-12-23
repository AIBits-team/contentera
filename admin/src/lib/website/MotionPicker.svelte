<script lang="ts">
  import { standard } from './animate';
  import type { Block } from './site';
  import { describe, directed, effects, limits, newMotion, starts, triggers, type Effect, type Motion } from './motion';
  let {
    block,
    save,
    play,
    visits,
    more
  }: {
    block: Block;
    save: (b: Block) => void;
    play: (m: Motion) => void;
    visits: boolean;
    more: () => void;
  } = $props();
  const list = $derived(block.motions ?? []);
  const first = $derived(list[0]);
  const choices = $derived(
    (Object.keys(effects) as Effect[]).filter((e) => e !== 'count' || block.kind === 'Stats' || first?.effect === e)
  );
  const names: Record<Effect, string> = {
    fade: 'Fade',
    slide: 'Slide',
    zoom: 'Zoom',
    focus: 'Focus',
    flip: 'Flip',
    reveal: 'Reveal',
    count: 'Count up',
    float: 'Float',
    parallax: 'Parallax'
  };
  const speeds = { Slow: 1.7, Normal: 1, Fast: 0.6 };
  const [shortest, longest] = limits.time;
  const timed = (effect: Effect, factor: number) =>
    Math.min(longest, Math.max(shortest, Math.round((standard(effect).time * factor) / 100) * 100));
  function store(next: Motion) {
    save({ ...block, motions: [next, ...list.slice(1)] });
    play(next);
  }
  function choose(effect: Effect) {
    const { when, repeat, rules } = first ?? newMotion(block.kind);
    const allowed = starts(effect);
    store({
      effect,
      when: allowed.includes(when) ? when : allowed[0],
      repeat,
      ...(directed.includes(effect) ? { side: 'up' as const } : {}),
      ...(rules ? { rules } : {})
    });
  }

  const buttonClass =
    'grid min-h-18 justify-items-center gap-2 rounded-md border border-line bg-panel px-1 pt-3 pb-2 text-sm whitespace-nowrap text-fg aria-pressed:border-accent aria-pressed:bg-selected aria-pressed:text-link';
  const textClass = 'mx-0 mt-3 mb-0 text-sm leading-[1.45] text-muted';
</script>

<div class="grid grid-cols-3 gap-2" role="group" aria-label="Effect">
  <button class={['group', buttonClass]} aria-pressed={!first} onclick={() => save({ ...block, motions: undefined })}><i class="box-border size-5 rounded-xs border-[1.5px] border-current opacity-75"></i>None</button>
  {#each choices as effect (effect)}<button class={['group', buttonClass]} aria-pressed={first?.effect === effect} onclick={() => choose(effect)}>
      <i
        class="size-5 rounded-xs bg-current opacity-75 motion-safe:group-hover:animate-[700ms_var(--ease-standard)_both] motion-safe:group-focus-visible:animate-[700ms_var(--ease-standard)_both]"
        style:animation-name="try-{effect === 'count' || effect === 'parallax' ? 'slide' : effect}"></i>{names[effect]}
    </button>{/each}
</div>
{#if first}
  <label class="mt-4 block">
    Starts when<select
      value={first.when}
      onchange={(e) => {
        const when = e.currentTarget.value as Motion['when'];
        store({ ...first, when, delay: when === 'delay' ? 3000 : undefined });
      }}
    >
      {#each starts(first.effect) as key (key)}<option value={key}>{triggers[key]}</option>{/each}
    </select>
  </label>
  {#if first.when !== 'scroll'}
    <div class="mt-3.5 grid grid-cols-[repeat(3,1fr)] gap-1 rounded-pill bg-page p-1" role="group" aria-label="Speed">
      {#each Object.entries(speeds) as [name, factor] (name)}<button class="min-h-8.5 rounded-pill border-0 bg-transparent px-2 py-0 text-sm text-fg aria-pressed:bg-panel aria-pressed:text-link aria-pressed:shadow-card"
          aria-pressed={(first.time ?? standard(first.effect).time) === (factor === 1 ? standard(first.effect).time : timed(first.effect, factor))}
          onclick={() => store({ ...first, time: factor === 1 ? undefined : timed(first.effect, factor) })}
        >
          {name}
        </button>{/each}
    </div>
  {/if}
  <p class={textClass}>{describe(first, visits)}</p>
  {#if list.length > 1}<p class={textClass}>This element has {list.length} animations. You are changing the first one.</p>{/if}
{:else}<p class={textClass}>Choose an effect to see it on the page.</p>{/if}
<div class="mt-3.5 flex gap-2">
  {#if first}<button onclick={() => play(first)}>Play</button>{/if}
  <button onclick={more}>More options</button>
</div>
