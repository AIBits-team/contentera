<script lang="ts">
  import Icon from '#lib/components/Icon.svelte';
  import { onMount } from 'svelte';
  import { art } from '#lib/website/art.ts';
  const slides = [
    ['Website Studio', 'Design pages together with AI.'],
    ['AI Assistant', 'Turn a brief into a first draft.'],
    ['Content Manager', 'Review your stories and track publishing.']
  ];
  let index = $state(0);
  let paused = $state(true);
  onMount(() => {
    const media = matchMedia('(prefers-reduced-motion: reduce), (max-width: 850px)');
    const update = () => {
      paused = media.matches;
    };
    update();
    media.addEventListener('change', update);
    const id = setInterval(() => {
      if (!paused && !document.hidden) index = (index + 1) % slides.length;
    }, 7000);
    return () => {
      clearInterval(id);
      media.removeEventListener('change', update);
    };
  });

  const iClass =
    'absolute top-[-1.1cqw] left-[-1.1cqw] size-[2cqw] border-[1.5px] border-accent bg-white even:right-[-1.1cqw] even:left-auto [&:nth-child(n_+_3)]:top-auto [&:nth-child(n_+_3)]:bottom-[-1.1cqw]';
  const graphicClass =
    'size-4.75 fill-none stroke-current stroke-[1.8] align-middle [stroke-linecap:round] [stroke-linejoin:round]';
  const windowClass =
    'overflow-hidden rounded-[3.5cqw] bg-white p-[6cqw] text-[length:3cqw] text-[#1d1d1f] shadow-[0_28px_65px_rgb(0_0_0_/_0.5),0_0_0_1px_rgb(255_255_255_/_0.2)]';
  const buttonClass =
    'grid size-9 place-items-center border-0 bg-transparent p-0 text-white hover:bg-[#ffffff22] focus-visible:outline-white';
</script>

<aside class="relative grid min-h-162.5 place-items-center overflow-hidden rounded-2xl bg-ink text-ink-text max-[850px]:hidden" aria-label="Contentera features">
  {#key index}
    <div class="@container relative -mt-12 w-[73%] max-w-[clamp(370px,58dvh,550px)] motion-safe:animate-appear" aria-hidden="true">
      {#if index === 0}
        <div class="overflow-hidden rounded-[3.5cqw] bg-white text-[#1d1d1f] shadow-[0_28px_65px_rgb(0_0_0_/_0.5),0_0_0_1px_rgb(255_255_255_/_0.2)]">
          <nav class="flex items-center gap-[3cqw] px-[5cqw] py-[3.6cqw] text-[length:2.45cqw] font-label"><strong class="mr-auto font-display text-[length:4cqw] leading-[normal] font-[700] tracking-[-0.18cqw]">Cedar Trails</strong>Home <span>Tours</span> About</nav>
          <img class="block h-[44cqw] w-full object-cover" src={art[0]} alt="" />
          <div class="px-[7cqw] pt-[6cqw] pb-[7cqw] font-display text-[length:8.7cqw] leading-[normal] font-[700] tracking-[-0.4cqw]">
            <span class="relative ml-[-1.5cqw] inline-block px-[1.5cqw] py-[0.6cqw] outline-2 outline-accent">Discover Kyoto<i class={iClass}></i><i class={iClass}></i><i class={iClass}></i><i class={iClass}></i></span><small class="mt-[3cqw] block font-sans text-[length:3cqw] leading-[1.5] font-normal tracking-normal">
              Walking tours through Japan’s ancient capital.
            </small>
          </div>
        </div>
        <div class="absolute bottom-[31cqw] left-[-7%] flex items-center gap-[3.3cqw] rounded-[2.6cqw] bg-white px-[3.6cqw] py-[2.7cqw] text-[length:3.6cqw] font-semibold text-[#1d1d1f] shadow-[0_12px_32px_rgb(0_0_0_/_0.25)] [&_svg]:size-[4cqw]">
          <b class="border-r border-r-[#e8e8ed] pr-[3cqw] text-[length:3cqw]">Heading</b><strong>B</strong><em>I</em><svg class={graphicClass} viewBox="0 0 24 24">
            <path d="M3 5H21M3 10H14M3 15H21M3 20H14" />
          </svg>
        </div>
        <div class="absolute top-[21%] right-[-7%] flex items-center gap-[1.7cqw] rounded-[2.6cqw] bg-white px-[3.6cqw] py-[2.7cqw] text-[length:3cqw] font-semibold text-[#1d1d1f] shadow-[0_12px_32px_rgb(0_0_0_/_0.25)] [&_svg]:size-[4cqw] [&_svg]:text-accent">
          <Icon name="spark" />Ask AI
        </div>
        <svg class="absolute bottom-[11cqw] left-[73%] size-[8cqw] fill-accent stroke-white stroke-[1.8] align-middle [filter:drop-shadow(0_2px_3px_rgb(0_0_0_/_0.25))] [stroke-linecap:round] [stroke-linejoin:round]" viewBox="0 0 32 32"><path d="M3 2L28 17L17 19L12 29Z" /></svg>
      {:else if index === 1}
        <div class={windowClass}>
          <strong class="text-[length:5cqw]">AI Assistant</strong>
          <div class="mt-[5cqw] mb-[4cqw] ml-auto w-[85%] rounded-[3cqw] bg-[#e5f0ff] p-[3cqw]">Write an introduction to Kyoto’s gardens.</div>
          <div>
            <img class="block h-[24cqw] w-full rounded-[2cqw] object-cover" src={art[1]} alt="" /><b class="mt-[3cqw] mb-[1cqw] block font-display text-[length:5cqw] leading-[normal] font-[700]">A quieter Kyoto</b>Follow mossy paths to hidden gardens, where
            the city slows to the sound of water.
          </div>
        </div>
      {:else}
        <div class={windowClass}>
          <strong class="text-[length:5cqw]">Articles</strong>
          {#each ['A weekend in Kyoto', 'Hidden gardens', 'The lake at dusk'] as article, i (article)}
            <div class="row flex items-center gap-[3cqw] border-t border-t-[#e8e8ed] py-[4cqw] font-semibold first-of-type:mt-[4cqw]">
              <img class="block h-[13cqw] w-[20cqw] rounded-[2cqw] object-cover" src={art[i]} alt="" />{article}<span class="ml-auto rounded-[6cqw] bg-[#e5f0ff] px-[2cqw] py-[1cqw] text-[length:2.4cqw] [.row:first-of-type_&]:bg-[#e5f7ec] [.row:first-of-type_&]:text-[#146438]">{['Published', 'In review', 'Draft'][i]}</span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/key}
  <div class="absolute bottom-[3%] text-center text-control text-ink-muted">
    <strong class="mb-1.25 block text-[20px] tracking-[-0.5px] text-white">{slides[index][0]}</strong>{slides[index][1]}
    <div class="mt-2 flex items-center justify-center">
      <button class="group {buttonClass}"
        aria-label={paused ? 'Play illustrations' : 'Pause illustrations'}
        onclick={() => (paused = !paused)}
      >
        <svg class={graphicClass} viewBox="0 0 24 24">
          {#if paused}<path d="M7 4L20 12L7 20Z" />{:else}<path d="M8 5V19M16 5V19" />{/if}
        </svg>
      </button>
      {#each slides as slide, i (slide[0])}<button class="group {buttonClass}"
          aria-label={'Show ' + slide[0]}
          aria-pressed={index === i}
          onclick={() => {
            paused = true;
            index = i;
          }}
        >
          <span class="size-2 rounded-xs bg-[#ffffff99] group-aria-pressed:w-5.5 group-aria-pressed:bg-white"></span>
        </button>{/each}
    </div>
  </div>
</aside>
