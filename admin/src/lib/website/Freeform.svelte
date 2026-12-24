<script lang="ts">
  import type { Snippet } from 'svelte';
  import { leftward, shape, styles, type Free } from './free';
  import { own } from './own';
  import type { Block } from './site';
  let {
    free,
    gap,
    blocks,
    editing = false,
    part,
    tools
  }: {
    free: Free;
    gap: number;
    blocks: Block[];
    editing?: boolean;
    part: Snippet<[number]>;
    /** Handles and guides of the editor. */
    tools?: Snippet;
  } = $props();
  const shapes = $derived(blocks.map((b) => shape(b.kind)));
  const look = $derived(styles(free, shapes));
  const arranged = $derived(!!free.Phone);

  /*
   * The grid lines come from free.ts, as variables for each screen: d for desktop, t for tablet and p
   * for phone. Sizes in cqw measure the row, so the arrangement keeps its proportions. A tablet uses the
   * desktop's arrangement unless it has its own. A phone shows one element below the other instead.
   */
  const rowClass = $derived([
    'free site:relative site:grid site:content-start site:w-full site:min-h-(--dmin,0) site:grid-cols-(--dc) site:grid-rows-(--dr)',
    'site:on-tablet:min-h-[var(--tmin,var(--dmin,0))] site:on-tablet:grid-cols-[var(--tc,var(--dc))] site:on-tablet:grid-rows-[var(--tr,var(--dr))]',
    'site:on-phone:min-h-(--pmin,0)',
    arranged
      ? 'site:on-phone:grid-cols-(--pc) site:on-phone:grid-rows-(--pr)'
      : 'site:on-phone:flex site:on-phone:flex-col site:on-phone:gap-(--between)',
    /* The name of an element stands above it, because many are too small to cover. */
    editing &&
      '[&_.selector]:top-auto! [&_.selector]:bottom-full! [&_.selector]:rounded-t-[7px]! [&_.selector]:rounded-b-none! [&_.selector]:touch-none data-live:cursor-grabbing data-live:select-none'
  ]);
  function elementClass(i: number) {
    const kind = shapes[i];
    const guest = look.on[i] !== undefined;
    const hug = kind === 'hug';
    const press = blocks[i].kind === 'Button';
    return [
      'el site:self-start site:[grid-area:var(--da)] site:on-tablet:[grid-area:var(--ta,var(--da))] site:away:hidden',
      kind,
      arranged && 'site:on-phone:[grid-area:var(--pa)]',
      /* A selected element does not rise above the ones that overlap it. */
      'site:isolate',
      guest
        ? 'guest site:absolute site:z-2 site:top-(--dy) site:left-(--dx) site:on-tablet:top-[var(--ty,var(--dy))] site:on-tablet:left-[var(--tx,var(--dx))]'
        : ['site:relative', free.Desktop[i].over && 'site:z-1'],
      guest &&
        (arranged
          ? 'site:on-phone:top-(--py) site:on-phone:left-(--px)'
          : 'site:on-phone:top-(--sy) site:on-phone:left-(--sx) site:on-phone:[translate:calc(-1*var(--sx))_calc(-1*var(--sy))]'),
      guest &&
        (!hug || press) && [
          'site:w-(--dw) site:on-tablet:w-[var(--tw,var(--dw))]',
          arranged
            ? 'site:on-phone:w-(--pw)'
            : hug
              ? 'site:on-phone:w-auto'
              : 'site:on-phone:w-[max(var(--dw),min(100%,220px))]'
        ],
      hug ? !(guest && press) && 'site:w-max' : 'site:@container',
      /* On a narrow screen a button gets wider for its label up to its neighbour, then the label takes two lines. */
      press
        ? guest
          ? 'site:min-w-min site:max-w-none'
          : 'site:min-w-full site:max-w-(--dm) site:on-tablet:max-w-[var(--tm,var(--dm))]'
        : ['site:min-w-0', hug && 'site:max-w-[100cqw]'],
      press && !guest && arranged && 'site:on-phone:max-w-(--pm)',
      press &&
        'site:part:min-w-min site:action:box-border site:action:w-full site:action:flex-1 site:action:text-center',
      !guest &&
        !arranged &&
        (hug
          ? 'site:on-phone:w-auto site:on-phone:max-w-full site:on-phone:min-w-0'
          : 'site:on-phone:w-full'),
      hug && leftward(free.Desktop[i]) && 'site:justify-self-end',
      /* The space around an element is what people drag, so the element brings none of its own. */
      'site:part:z-auto site:part:pt-0 site:tail:my-0',
      hug &&
        'site:plain:[background:none]! site:plain:shadow-none site:[&_.actions]:my-0 site:[&_.inside]:p-(--inner,0)',
      kind === 'fill' && [
        'site:part:aspect-(--dh) site:on-tablet:part:aspect-[var(--th,var(--dh))]',
        arranged ? 'site:on-phone:part:aspect-(--ph)' : 'site:on-phone:part:aspect-(--sh)',
        'site:picture:absolute site:picture:inset-0 site:picture:h-full site:picture:min-h-0 site:picture:aspect-auto'
      ],
      /* While someone drags, arrange.ts places every element, and not the grid lines. */
      editing &&
        '[[data-live]_&]:absolute! [[data-live]_&]:m-0! [[data-live]_&]:max-w-none! [[data-live]_&]:min-w-0! [[data-live]_&]:[grid-area:auto]! [[data-live]_&]:[translate:none]! motion-safe:[[data-live]_&]:[transition:left_150ms,top_150ms]',
      editing &&
        kind === 'fill' &&
        '[[data-live]_&>section]:aspect-auto! [[data-live]_&>section]:h-full!'
    ];
  }
</script>

{#snippet element(i: number)}
  <div
    class={[elementClass(i), own(look.parts[i])]}
    data-el={i}
  >
    {@render part(i)}
    {#each look.on as host, k (k)}{#if host === i}{@render element(k)}{/if}{/each}
  </div>
{/snippet}
<div class={[rowClass, own(look.row, { '--between': gap + 4 + 'px' })]}>
  {#each look.on as host, i (i)}{#if host === undefined}{@render element(i)}{/if}{/each}
  {@render tools?.()}
</div>
