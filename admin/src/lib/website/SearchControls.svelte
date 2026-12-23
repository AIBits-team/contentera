<script lang="ts">
  import type { Site, WebPage } from './site';
  import { languages, preview, type PageSeo, type SiteSeo } from './seo';
  let {
    site,
    page,
    savePage,
    saveSite,
    image
  }: {
    site: Site;
    page: WebPage;
    savePage: (value: PageSeo) => void;
    saveSite: (value: SiteSeo) => void;
    image: (target: 'pageShare' | 'siteShare' | 'icon') => void;
  } = $props();
  const id = $props.id();
  const result = $derived(preview(site, page));
  const automatic = $derived(preview(site, { ...page, seo: undefined }));
  const own = (delta: PageSeo) => savePage({ ...page.seo, ...delta });
  const all = (delta: SiteSeo) => saveSite({ ...site.seo, ...delta });
</script>

{#snippet picture(name: string, chosen: string | undefined, choose: () => void, remove: () => void)}
  <div class="mt-4 flex items-center gap-2">
    <span class="flex-1">{name}<small class="mt-1 block text-muted">{chosen ? 'Chosen from the library' : 'Automatic'}</small></span>
    <button aria-label={(chosen ? 'Change ' : 'Choose ') + name.toLowerCase()} onclick={choose}>
      {chosen ? 'Change' : 'Choose'}
    </button>
    {#if chosen}<button aria-label={'Remove ' + name.toLowerCase()} onclick={remove}>Remove</button>{/if}
  </div>
{/snippet}

<div class="mb-5 grid grid-cols-[repeat(auto-fit,minmax(min(100%,320px),1fr))] gap-7">
  <section class="min-w-0" aria-labelledby={id + '-page'}>
    <h3 class="mx-0 mt-0 mb-3" id={id + '-page'}>{page.name} page</h3>
    <div class="rounded-lg bg-page px-4 py-3.5 wrap-anywhere" role="group" aria-label="Search result preview">
      {#if page.seo?.hidden}<p class="m-0!">Search engines are asked not to list this page.</p>{:else}
        <small class="mt-1 block text-muted">{result.url ?? 'Your web address'}</small>
        <strong class="my-0.5 block text-link">{result.title}</strong>
        <p class="m-0!">{result.description}</p>
      {/if}
    </div>
    <label class="mt-3.5 block">
      Search title<input class="mt-1.5 box-border block w-full"
        maxlength="120"
        placeholder={automatic.title}
        value={page.seo?.title ?? ''}
        onchange={(e) => own({ title: e.currentTarget.value })}
      />
    </label>
    <small class="mt-1 block text-muted">{result.title.length} characters. Up to 60 usually fits in search results.</small>
    <label class="mt-3.5 block">
      Description<textarea class="mt-1.5 box-border block w-full"
        rows="3"
        maxlength="320"
        placeholder={automatic.description}
        value={page.seo?.description ?? ''}
        onchange={(e) => own({ description: e.currentTarget.value })}
      ></textarea>
    </label>
    <small class="mt-1 block text-muted">{result.description.length} characters. Up to 160 usually fits in search results.</small>
    {@render picture(
      'Page sharing image',
      page.seo?.image,
      () => image('pageShare'),
      () => own({ image: undefined })
    )}
    <label class="mt-3.5 flex items-center gap-2">
      <input class="m-0 w-auto"
        type="checkbox"
        checked={!!page.seo?.hidden}
        onchange={(e) => own({ hidden: e.currentTarget.checked || undefined })}
      />Hide this page from search engines
    </label>
  </section>
  <section class="min-w-0" aria-labelledby={id + '-site'}>
    <h3 class="mx-0 mt-0 mb-3" id={id + '-site'}>Whole website</h3>
    <label class="mt-3.5 block">
      Website name<input class="mt-1.5 box-border block w-full"
        maxlength="64"
        value={site.seo?.name ?? ''}
        onchange={(e) => all({ name: e.currentTarget.value })}
      />
    </label>
    <label class="mt-3.5 block">
      Web address<input class="mt-1.5 box-border block w-full"
        type="url"
        placeholder="https://example.com"
        value={site.seo?.url ?? ''}
        onchange={(e) => all({ url: e.currentTarget.value })}
      />
    </label>
    <small class="mt-1 block text-muted">Turns on the sitemap, canonical links and images in social posts.</small>
    <label class="mt-3.5 block">
      Language<select class="mt-1.5 box-border block w-full"
        value={site.seo?.lang ?? 'en'}
        onchange={(e) => all({ lang: e.currentTarget.value })}
      >
        {#each Object.entries(languages) as [code, name] (code)}<option value={code}>{name}</option>{/each}
      </select>
    </label>
    {@render picture(
      'Browser tab icon',
      site.seo?.icon,
      () => image('icon'),
      () => all({ icon: undefined })
    )}
    {@render picture(
      'Default sharing image',
      site.seo?.image,
      () => image('siteShare'),
      () => all({ image: undefined })
    )}
  </section>
</div>
