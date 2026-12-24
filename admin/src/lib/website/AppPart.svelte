<!--
  What an installable website adds for visitors: the offer to install it at the end of each page, and the page
  that stands in for one that is not saved. The offer is hidden until install.ts knows that it can work.
-->
<script lang="ts">
  import { appName, appWords, siteName } from './app';
  import { contrast, defaults, fontStack } from './catalog';
  import { own } from './own';
  import type { Site } from './site';
  let { site, offline = false, icon }: {
    site: Pick<Site, 'app' | 'seo' | 'theme' | 'pages'>;
    offline?: boolean;
    icon: string;
  } = $props();
  const t = $derived({ ...defaults, ...site.theme });
  const words = $derived(appWords(site.seo?.lang));
  const name = $derived(appName(site));
  const button =
    'site:inline-flex site:items-center site:justify-center site:m-0 site:min-h-12 site:px-5.5 site:py-2 site:rounded-button site:border-0 site:bg-accent site:text-on-brand site:font-[inherit] site:text-[15px]/[1.3] site:font-semibold site:cursor-pointer';
  const title = 'site:m-0 site:font-display site:font-normal site:text-ink ';
  const step = 'site:flex site:items-center site:gap-3.5';
  const sign = 'site:grid site:place-items-center site:flex-none site:size-11 site:rounded-[12px] site:bg-[color-mix(in_srgb,var(--ink-base)_8%,var(--paper))]';
</script>

{#snippet drawing(path: string)}
  <span class={sign} aria-hidden="true"><svg class="site:block" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d={path} /></svg></span>
{/snippet}

<div
  class={[
    own({
      '--accent': t.accent,
      '--paper': t.paper,
      '--ink-base': t.ink,
      '--line': 'color-mix(in srgb, ' + t.ink + ' 18%, ' + t.paper + ')',
      '--onbrand': contrast(t.accent, '#ffffff') >= 4.5 ? 'white' : 'black',
      '--round': t.radius + 'px',
      '--display': fontStack(t.font, true, t.fonts),
      'font-family': fontStack(t.body ?? 'system-ui', true, t.fonts)
    }),
    'site:bg-paper site:text-ink'
  ]}
>
  {#if offline}
    <header class="site:box-border site:px-5 site:py-3 site:border-0 site:border-b site:border-solid site:border-line">
      <a class="site:block site:font-display site:text-[19px]/[44px] site:text-ink site:no-underline" href="/">{siteName(site)}</a>
    </header>
    <main data-offline class="site:box-border site:min-h-[calc(100dvh-69px)] site:max-w-[640px] site:mx-auto site:px-5 site:py-11 site:text-[17px]/[1.6]">
      <h1 class={title + 'site:text-[34px]/[1.15]'}>{words.offline}</h1>
      <p class="site:mx-0 site:my-4.5">{words.missing}</p>
      <button type="button" class={button} data-again>{words.again}</button>
      <div data-saved hidden class="site:mt-9 site:[&[hidden]]:hidden">
        <h2 class="site:m-0 site:mb-3 site:font-[inherit] site:text-[16px]/[1.5] site:font-semibold">{words.saved}</h2>
        <nav aria-label={words.saved} class="site:[&_a]:flex site:[&_a]:items-center site:[&_a]:min-h-14 site:[&_a]:border-0 site:[&_a]:border-t site:[&_a]:border-solid site:[&_a]:border-line site:[&_a]:text-ink site:[&_a]:text-[16px]/[1.4] site:[&_a]:font-semibold site:[&_a]:no-underline"></nav>
      </div>
    </main>
  {:else}
    <aside data-install hidden aria-label={words.install} class="site:box-border site:px-5 site:py-7 site:bg-[color-mix(in_srgb,var(--ink-base)_6%,var(--paper))] site:[&[hidden]]:hidden">
      <div class="site:flex site:flex-wrap site:items-center site:justify-center site:gap-x-8 site:gap-y-4">
        <div class="site:flex site:items-center site:gap-3.5 site:text-[14px]/[1.45]">
          <img class="site:block site:flex-none site:size-12 site:rounded-[11px]" src={icon} alt="" width="48" height="48" loading="lazy" />
          <span><b class="site:block site:text-[16px] site:font-semibold">{words.take(name)}</b>{words.why}</span>
        </div>
        <button type="button" class={button} data-install-now>{words.install}</button>
      </div>
    </aside>
    <dialog data-install-steps aria-labelledby="install-title" class="site:box-border site:w-full site:max-w-[430px] site:mx-auto site:mt-auto site:mb-0 site:p-0 site:border-0 site:rounded-t-[20px] site:bg-paper site:text-ink site:[&::backdrop]:bg-[#00000066]">
      <div class="site:flex site:flex-col site:gap-5 site:px-5 site:pt-7 site:pb-8">
        <div class="site:flex site:items-center site:gap-3.5 site:text-[14px]/[1.45]">
          <img class="site:block site:flex-none site:size-14 site:rounded-[13px]" src={icon} alt="" width="56" height="56" loading="lazy" />
          <span><h2 id="install-title" class={title + 'site:text-[23px]/[1.2]'}>{words.title(name)}</h2>{words.steps}</span>
        </div>
        <ol class="site:flex site:flex-col site:gap-3.5 site:m-0 site:p-0 site:list-none site:text-[16px]/[1.45]">
          <li class={step}>{@render drawing('M12 15V3M8 7l4-4 4 4M6 11H5v10h14V11h-1')}<span>1. {words.share[0]}<b>{words.share[1]}</b>{words.share[2]}</span></li>
          <li class={step}>{@render drawing('M4 4h16v16H4zM12 8v8M8 12h8')}<span>2. {words.add[0]}<b>{words.add[1]}</b>{words.add[2]}</span></li>
        </ol>
        <form method="dialog" class="site:flex site:m-0"><button class={button + ' site:flex-1'}>{words.done}</button></form>
      </div>
    </dialog>
  {/if}
</div>
