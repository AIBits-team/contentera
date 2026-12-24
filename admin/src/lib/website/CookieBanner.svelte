<!--
  Asks visitors before statistics and marketing tools load. It is hidden until its script runs, because
  without the script nothing loads either. It comes first on the page for keyboards. Published pages and Studio's test use the same markup.
-->
<script lang="ts">
  import { asks, wording } from './connections';
  import { contrast, defaults, fontStack } from './catalog';
  import { own } from './own';
  import type { Site } from './site';
  let {
    site,
    href,
    again = false
  }: {
    site: Pick<Site, 'connections' | 'code' | 'banner' | 'seo' | 'theme' | 'pages'>;
    href?: (id: string) => string;
    /** The button at the end of the page that opens the banner again. */
    again?: boolean;
  } = $props();
  const t = $derived({ ...defaults, ...site.theme });
  const words = $derived(wording(site));
  const asked = $derived(asks(site));
  const privacy = $derived(site.pages.find((p) => p.id === site.banner?.privacy));
  const button =
    'site:m-0 site:min-h-11 site:px-4.5 site:py-2 site:rounded-button site:border site:border-solid site:border-accent site:font-[inherit] site:text-[15px]/[1.3] site:font-semibold site:cursor-pointer site:flex-[1_1_150px] ';
  // Refusing looks the same as accepting, on purpose.
  const solid = button + 'site:bg-accent site:text-on-brand';
  const line = 'site:text-ink site:font-normal site:text-[15px]/[1.5] site:m-0 site:flex site:items-start site:gap-3 site:py-2.5 site:border-0 site:border-t site:border-solid site:border-line';
  const box = 'site:flex-none site:size-5 site:m-0 site:mt-0.5 site:accent-(--accent)';
</script>

<div
  class={own({
    '--accent': t.accent,
    '--paper': t.paper,
    '--ink-base': t.ink,
    '--line': 'color-mix(in srgb, ' + t.ink + ' 18%, ' + t.paper + ')',
    '--onbrand': contrast(t.accent, '#ffffff') >= 4.5 ? 'white' : 'black',
    '--round': t.radius + 'px',
    'font-family': fontStack(t.body ?? 'system-ui', true, t.fonts)
  })}
>
{#if again}
  <div data-cookies-again hidden class="site:bg-paper site:text-ink site:text-center site:px-5 site:py-1 site:[&[hidden]]:hidden">
    <button type="button" class="site:min-h-11 site:px-3 site:py-0 site:m-0 site:border-0 site:bg-transparent site:font-[inherit] site:text-[14px] site:text-ink site:underline site:cursor-pointer">{words.again}</button>
  </div>
{:else}
  <div
    data-cookies-banner
    hidden
    tabindex="-1"
    role="region"
    aria-labelledby="cookies-title"
    class={[
      'site:fixed site:z-50 site:bottom-3 site:left-3 site:box-border site:max-h-[calc(100dvh-24px)] site:overflow-auto site:p-5 site:rounded-[max(var(--round),12px)] site:bg-paper site:text-ink site:text-[15px]/[1.5] site:text-left site:shadow-[0_12px_40px_#00000047] site:[&[hidden]]:hidden',
      site.banner?.corner ? 'site:w-[min(420px,calc(100%-24px))]' : 'site:right-3'
    ]}
  >
    <h2 id="cookies-title" class="site:m-0 site:font-[inherit] site:text-[18px]/[1.3] site:font-semibold">{words.title}</h2>
    <p class="site:mx-0 site:mt-1.5 site:mb-4">
      {words.text}
      {#if privacy}{#if href}<a class="site:text-ink site:underline" href={href(privacy.id)}>{privacy.name}</a>{:else}<u>{privacy.name}</u>{/if}{/if}
    </p>
    {#if asked.length > 1}
      <div data-cookies-more hidden class="site:mb-4 site:[&[hidden]]:hidden">
        <label class={line}>
          <input class={box} type="checkbox" checked disabled />
          <span><b>{words.necessary[0]}</b><br />{words.necessary[1]}</span>
        </label>
        {#each asked as purpose (purpose)}<label class={line}>
            <input class={box} type="checkbox" name={purpose} />
            <span><b>{words[purpose][0]}</b><br />{words[purpose][1]}</span>
          </label>{/each}
      </div>
    {:else}{#each asked as purpose (purpose)}<input type="checkbox" name={purpose} hidden />{/each}{/if}
    <div class={['site:flex site:flex-wrap site:gap-2.5', !site.banner?.corner && 'site:max-w-[620px]']}>
      <button type="button" class={solid} data-answer="accept">{words.accept}</button>
      <button type="button" class={solid} data-answer="refuse">{words.refuse}</button>
      {#if asked.length > 1}
        <button type="button" class={button + 'site:bg-transparent site:text-ink site:[&[hidden]]:hidden'} data-cookies-choose>{words.choose}</button>
        <button type="button" hidden class={button + 'site:bg-transparent site:text-ink site:[&[hidden]]:hidden'} data-cookies-keep>{words.save}</button>
      {/if}
    </div>
  </div>
{/if}
</div>
