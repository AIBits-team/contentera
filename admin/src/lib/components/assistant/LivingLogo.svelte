<!--
  The mark beside the assistant's newest message. The dot shows how the work is going: it breathes while
  the person writes, circles while the assistant thinks, and falls when it is stuck. Decorative: the
  words beside it say the same. It stands still for people who turned motion off.
-->
<script lang="ts">
  import type { Mood } from '#lib/agent/chat.svelte.ts';

  let { mood, size = 40, progress = 0 }: { mood: Mood; size?: number; /** 0 to 1, for `working`. */ progress?: number } = $props();
  const whole = $derived(mood === 'thinking' || mood === 'working');
</script>

<svg class="block flex-none overflow-visible" width={size} height={size} viewBox="172 172 680 680" fill="none" aria-hidden="true" data-mood={mood}>
  <g transform="translate(512 512)" stroke-width="96" stroke-linecap="round">
    {#if whole || mood === 'done'}
      <circle r="230" class={whole ? 'stroke-line' : 'stroke-current'} />
    {:else}
      <path d="M147.8 -176.2A230 230 0 1 0 147.8 176.2" class="stroke-current" />
    {/if}
    {#if mood === 'thinking'}
      <g class="motion-safe:animate-orbit"><circle cx="230" r="74" class="fill-icon-accent" /></g>
    {:else if mood === 'working'}
      <circle r="230" pathLength="100" stroke-dasharray="{Math.max(4, progress * 100)} 200" transform="rotate(-90)" class="stroke-icon-accent transition-[stroke-dasharray] duration-500" />
    {:else if mood === 'done'}
      <path d="M-87 8l62 62 118-132" stroke-width="64" stroke-linejoin="round" class="stroke-icon-accent" />
    {:else if mood === 'stuck'}
      <circle cx="240" cy="210" r="58" class="fill-warn-fg" />
    {:else}
      {#if mood === 'waiting'}<circle cx="218" r="100" stroke-width="20" class="stroke-icon-accent opacity-45 motion-safe:animate-halo" />{/if}
      <circle cx="218" r="58" class={['origin-center fill-icon-accent [transform-box:fill-box]', mood === 'listening' && 'motion-safe:animate-breathe']} />
    {/if}
  </g>
</svg>
