<script lang="ts">
  import type { Kind } from './site';
  import { forms } from './catalog';
  let { kind }: { kind: Kind } = $props();
  const glyphs: Partial<Record<Kind, string>> = {
    Heading: 'H₁',
    Text: '¶',
    'Rich text': 'B  I',
    Icon: '✦',
    Author: '◉',
    Logo: '◆',
    Search: '⌕',
    Filters: '☷',
    Countdown: '12:30',
    Stats: '85%',
    Testimonials: '“ ”',
    Breadcrumbs: 'A › B',
    Pagination: '‹ 1 ›',
    Caption: 'Aa',
    Spacer: '↕',
    Divider: '────',
    'Social links': '● ◉ ●',
    Carousel: '‹ ▧ ›',
    Video: '▶',
    YouTube: '▶ YT',
    'Flash banner': '▬ ×',
    Pricing: '$  $$',
    Consent: '☑',
    Modal: '⧉',
    Vimeo: '▶ V',
    Audio: '♪ ───',
    Map: '⌖',
    'Before and after': '◧ ◨',
    'Comparison table': '✓  ✕',
    Team: '◉ ◉ ◉',
    Timeline: '•─•─•',
    Popup: '⧉ ×',
    'Floating button': '▂ ◖●◗',
    'Section menu': '§ § §'
  };
</script>

<svg aria-hidden="true" width="58" height="32" viewBox="0 0 58 32" fill="currentColor">
  {#if glyphs[kind]}<text x="29" y="22" font-size="15" font-weight="600" text-anchor="middle">
      {glyphs[kind]}
    </text>
  {:else if kind === 'Header' || kind === 'Footer' || kind === 'Menu'}
    <g transform={kind === 'Footer' ? 'translate(0 15)' : 'translate(0 4)'}>
      <rect x="4" y="0" width="50" height="12" rx="3" opacity=".15" /><circle cx="11" cy="6" r="3" /><path
        d="M22 6h7m3 0h7m3 0h7"
        stroke="currentColor"
        stroke-width="2"
      />
    </g>
  {:else if ['Hero', 'Image', 'Card', 'Articles', 'Article detail'].includes(kind)}
    <rect x="5" y="4" width="48" height="24" rx="3" opacity=".15" />
    {#if kind === 'Hero'}<path d="M9 10h17v3H9zm0 6h13v1H9zm0 5h9v3H9zM30 23l8-10 4 5 3-3 5 8z" />
    {:else}<circle cx="19" cy="11" r="3" /><path d="M9 25l13-10 5 5 10-11 12 16z" />{/if}
  {:else if ['Button', 'Button group', 'Badge', 'Call to action'].includes(kind)}
    <rect x="8" y="9" width="42" height="14" rx={kind === 'Badge' ? 7 : 3} /><path
      d="M17 16h23"
      stroke="white"
      stroke-width="2"
    />
  {:else if forms.includes(kind) || kind === 'Newsletter'}
    <path d="M9 5h40v6H9zm0 9h40v6H9z" opacity=".3" /><rect x="9" y="23" width="18" height="5" rx="2" />
  {:else if ['Accordion', 'FAQ', 'Collection list', 'Related posts'].includes(kind)}
    {#each [5, 14, 23] as y (y)}<rect x="6" {y} width="46" height="5" rx="2" opacity=".25" /><rect
        x="9"
        y={y + 2}
        width="20"
        height="1"
      /><circle cx="47" cy={y + 2.5} r="1.6" />{/each}
  {:else}
    {#each [6, 22, 38] as x (x)}<rect {x} y="6" width="14" height="20" rx="2" opacity=".2" /><rect
        x={x + 2}
        y="9"
        width="10"
        height="7"
        rx="1"
      /><rect x={x + 2} y="19" width="8" height="2" />{/each}
  {/if}
</svg>

<style>
  svg {
    display: block;
    margin: 2px auto;
    color: var(--link);
    max-width: 100%;
  }
</style>
