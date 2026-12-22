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
</script>

<div class="effects" role="group" aria-label="Effect">
  <button aria-pressed={!first} onclick={() => save({ ...block, motions: undefined })}><i class="none"></i>None</button>
  {#each choices as effect (effect)}<button aria-pressed={first?.effect === effect} onclick={() => choose(effect)}>
      <i class={effect}></i>{names[effect]}
    </button>{/each}
</div>
{#if first}
  <label>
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
    <div class="speeds" role="group" aria-label="Speed">
      {#each Object.entries(speeds) as [name, factor] (name)}<button
          aria-pressed={(first.time ?? standard(first.effect).time) === (factor === 1 ? standard(first.effect).time : timed(first.effect, factor))}
          onclick={() => store({ ...first, time: factor === 1 ? undefined : timed(first.effect, factor) })}
        >
          {name}
        </button>{/each}
    </div>
  {/if}
  <p>{describe(first, visits)}</p>
  {#if list.length > 1}<p>This element has {list.length} animations. You are changing the first one.</p>{/if}
{:else}<p>Choose an effect to see it on the page.</p>{/if}
<div class="line">
  {#if first}<button onclick={() => play(first)}>Play</button>{/if}
  <button onclick={more}>More options</button>
</div>

<style>
  .effects {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }
  .effects button {
    display: grid;
    justify-items: center;
    gap: 8px;
    min-height: 72px;
    padding: 12px 4px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-2);
    background: var(--surface);
    color: var(--text);
    font-size: var(--text-sm);
    white-space: nowrap;
  }
  button[aria-pressed='true'] {
    border-color: var(--editor-accent);
    background: var(--selected);
    color: var(--link);
  }
  i {
    width: 20px;
    height: 20px;
    border-radius: 5px;
    background: currentColor;
    opacity: 0.75;
  }
  .none {
    background: none;
    border: 1.5px solid;
    box-sizing: border-box;
  }
  label {
    display: block;
    margin-top: 16px;
  }
  .speeds {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 4px;
    margin-top: 14px;
    padding: 4px;
    border-radius: var(--radius-pill);
    background: var(--surface-2);
  }
  .speeds button {
    min-height: 34px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-pill);
    background: none;
    color: var(--text);
    font-size: var(--text-sm);
  }
  .speeds button[aria-pressed='true'] {
    background: var(--surface);
    color: var(--link);
    box-shadow: var(--shadow);
  }
  p {
    margin: 12px 0 0;
    color: var(--text-muted);
    font-size: var(--text-sm);
    line-height: 1.45;
  }
  .line {
    display: flex;
    gap: 8px;
    margin-top: 14px;
  }
  @media (prefers-reduced-motion: no-preference) {
    .effects button:is(:hover, :focus-visible) i {
      animation: 0.7s var(--ease) both;
    }
    .effects button:is(:hover, :focus-visible) .fade {
      animation-name: fade;
    }
    .effects button:is(:hover, :focus-visible) :is(.slide, .count, .parallax) {
      animation-name: slide;
    }
    .effects button:is(:hover, :focus-visible) .zoom {
      animation-name: zoom;
    }
    .effects button:is(:hover, :focus-visible) .focus {
      animation-name: focus;
    }
    .effects button:is(:hover, :focus-visible) .flip {
      animation-name: flip;
    }
    .effects button:is(:hover, :focus-visible) .reveal {
      animation-name: reveal;
    }
    .effects button:is(:hover, :focus-visible) .float {
      animation-name: float;
    }
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  @keyframes slide {
    from {
      opacity: 0;
      translate: 0 14px;
    }
  }
  @keyframes zoom {
    from {
      opacity: 0;
      scale: 0.4;
    }
  }
  @keyframes focus {
    from {
      opacity: 0;
      filter: blur(6px);
    }
  }
  @keyframes flip {
    from {
      opacity: 0;
      transform: perspective(80px) rotateX(80deg);
    }
  }
  @keyframes reveal {
    from {
      clip-path: inset(0 100% 0 0);
    }
  }
  @keyframes float {
    50% {
      translate: 0 -6px;
    }
  }
</style>
