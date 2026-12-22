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
  <div class="picture">
    <span>{name}<small>{chosen ? 'Chosen from the library' : 'Automatic'}</small></span>
    <button aria-label={(chosen ? 'Change ' : 'Choose ') + name.toLowerCase()} onclick={choose}>
      {chosen ? 'Change' : 'Choose'}
    </button>
    {#if chosen}<button aria-label={'Remove ' + name.toLowerCase()} onclick={remove}>Remove</button>{/if}
  </div>
{/snippet}

<div class="search">
  <section aria-labelledby={id + '-page'}>
    <h3 id={id + '-page'}>{page.name} page</h3>
    <div class="result" role="group" aria-label="Search result preview">
      {#if page.seo?.hidden}<p>Search engines are asked not to list this page.</p>{:else}
        <small>{result.url ?? 'Your web address'}</small>
        <strong>{result.title}</strong>
        <p>{result.description}</p>
      {/if}
    </div>
    <label>
      Search title<input
        maxlength="120"
        placeholder={automatic.title}
        value={page.seo?.title ?? ''}
        onchange={(e) => own({ title: e.currentTarget.value })}
      />
    </label>
    <small>{result.title.length} characters. Up to 60 usually fits in search results.</small>
    <label>
      Description<textarea
        rows="3"
        maxlength="320"
        placeholder={automatic.description}
        value={page.seo?.description ?? ''}
        onchange={(e) => own({ description: e.currentTarget.value })}
      ></textarea>
    </label>
    <small>{result.description.length} characters. Up to 160 usually fits in search results.</small>
    {@render picture(
      'Page sharing image',
      page.seo?.image,
      () => image('pageShare'),
      () => own({ image: undefined })
    )}
    <label class="check">
      <input
        type="checkbox"
        checked={!!page.seo?.hidden}
        onchange={(e) => own({ hidden: e.currentTarget.checked || undefined })}
      />Hide this page from search engines
    </label>
  </section>
  <section aria-labelledby={id + '-site'}>
    <h3 id={id + '-site'}>Whole website</h3>
    <label>
      Website name<input
        maxlength="64"
        value={site.seo?.name ?? ''}
        onchange={(e) => all({ name: e.currentTarget.value })}
      />
    </label>
    <label>
      Web address<input
        type="url"
        placeholder="https://example.com"
        value={site.seo?.url ?? ''}
        onchange={(e) => all({ url: e.currentTarget.value })}
      />
    </label>
    <small>Turns on the sitemap, canonical links and images in social posts.</small>
    <label>
      Language<select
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

<style>
  .search {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 320px), 1fr));
    gap: 28px;
    margin-bottom: 20px;
  }
  section {
    min-width: 0;
  }
  h3 {
    margin: 0 0 12px;
  }
  label,
  small {
    display: block;
  }
  label {
    margin-top: 14px;
  }
  small {
    margin-top: 4px;
    color: var(--text-muted);
  }
  .result {
    padding: 14px 16px;
    background: var(--bg);
    border-radius: var(--radius-card);
    overflow-wrap: anywhere;
  }
  .result strong {
    display: block;
    margin: 2px 0;
    color: var(--link);
  }
  .result p {
    margin: 0;
  }
  .picture {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 16px;
  }
  .picture span {
    flex: 1;
  }
  label:not(.check) :is(input, select, textarea) {
    display: block;
    box-sizing: border-box;
    width: 100%;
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
</style>
