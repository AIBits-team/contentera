<!--
  One section of a page, drawn by the website's theme. It stands in a shadow root, so that the styles of the
  theme and of the admin app never mix.
-->
<script lang="ts">
  import { propsOf, sectionFor } from './themes';
  import type { OpenTheme } from './themed.svelte';
  import type { Theme } from './catalog';
  import { withDarkPicture, withSwitch } from './lookswitch';
  import type { WebPage } from './site';
  let {
    theme,
    page,
    i,
    visit,
    follow,
    look,
    dark,
    flip
  }: {
    theme: OpenTheme;
    page: WebPage;
    i: number;
    /** Links work, because somebody tries the website. */
    visit: boolean;
    follow?: (id: string) => void;
    look: Theme;
    /** Shows the dark version. */
    dark: boolean;
    /** Shows the other version. */
    flip?: () => void;
  } = $props();
  const job = $derived.by(() => {
    const manifest = theme.pack!.manifest;
    const section = sectionFor(page.blocks[i], manifest)!;
    // Pictures can be large, so only a short address goes to the builder.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- it is complete before anybody reads it
    const ids = new Map<string, string>();
    const props = propsOf(i, page, theme.pack!, section, {
      site: { package: theme.site.package, theme: look },
      href: (id) => '#page-' + id,
      picture(id) {
        const at = '/media/p' + ids.size;
        ids.set(at, id);
        return { src: at, alt: '' };
      }
    });
    const { settings = {}, kind } = page.blocks[i];
    let dress = (html: string) => withSwitch(html, look.mode === 'switch', kind === 'Header', dark);
    if (settings.darkImage && props.image) {
      const { src } = props.image;
      const other = '/media/p' + ids.size;
      ids.set(other, settings.darkImage);
      const usual = dress;
      dress = (html) => withDarkPicture(usual(html), src, { src: other });
    }
    return { name: section.name, props, ids, dress, key: theme.key(section.name, props) };
  });
  // Only another question matters, not a new object with the same content.
  const key = $derived(job.key);
  $effect(() => {
    void key;
    return theme.want({ key, name: job.name, props: job.props });
  });
  const got = $derived(theme.get(key));
  let ready = $state(false);
  let host = $state<HTMLElement>();
  $effect(() => {
    if (!host || typeof got !== 'string') return;
    const root = host.shadowRoot ?? host.attachShadow({ mode: 'open' });
    let current = true;
    void theme.fill(job.dress(got), job.ids).then((html) => {
      if (!current) return;
      // Contentera checked this HTML after the theme wrote it (render/themes/check.mjs).
      const body = document.createElement('div');
      body.className = dark ? 'theme dusk' : 'theme';
      body.innerHTML = html;
      root.adoptedStyleSheets = [theme.look()];
      root.replaceChildren(body);
      ready = true;
    });
    return () => (current = false);
  });
  function press(node: HTMLElement) {
    const click = (e: MouseEvent) => {
      if (e.composedPath().some((el) => el instanceof HTMLElement && el.hasAttribute('data-look-switch'))) return flip?.();
      const link = e.composedPath().find((el): el is HTMLAnchorElement => el instanceof HTMLAnchorElement);
      if (!link) return;
      e.preventDefault();
      const [, id] = /^#page-(.+)$/.exec(link.getAttribute('href') ?? '') ?? [];
      if (visit && id) follow?.(id);
    };
    node.addEventListener('click', click);
    return { destroy: () => node.removeEventListener('click', click) };
  }
</script>

<div class={['[contain:layout]', !ready && 'hidden']} bind:this={host} use:press></div>
{#if got && typeof got !== 'string'}
  <div class="rounded-lg bg-warn-bg p-4 text-sm text-warn-fg" role="alert">
    <b class="block text-body">{theme.pack!.manifest.name} cannot draw this section</b>{got.error}
    <button class="link block" onclick={() => theme.again(key)}>Try again</button>
  </div>
{:else if !ready}<p class="m-0 p-10 text-center text-sm text-muted">Drawing the section…</p>{/if}
