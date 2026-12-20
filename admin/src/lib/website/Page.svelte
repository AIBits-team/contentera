<script lang="ts">
  import type { WebPage, Block } from './site';
  import { articles, picture } from './delivery';
  import { art } from './art';
  let {
    page,
    index,
    active = -1,
    select,
    update,
    follow,
    editLink,
    href,
    phone = false
  }: {
    page: WebPage;
    index: number;
    active?: number;
    select?: (i: number) => void;
    update?: (i: number, b: Block, merge: boolean) => void;
    follow?: (id: string) => void;
    editLink?: (i: number) => void;
    href?: (id: string) => string;
    phone?: boolean;
  } = $props();
  function edit(node: HTMLElement, props: { i: number; key: 'heading' | 'text'; value: string }) {
    let data = props;
    function sync(p: typeof data) {
      data = p;
      if (document.activeElement !== node && node.textContent !== p.value) node.textContent = p.value;
    }
    let changed = false;
    function commit(e: Event) {
      const s = node.innerText.trim();
      const { key, i, value } = data;
      if ((!s && key === 'heading') || s.length > (key === 'heading' ? 240 : 12000)) {
        if (e.type === 'blur') node.textContent = value;
        return;
      }
      if (s !== value) {
        update?.(i, { ...page.blocks[i], [key]: s }, changed);
        changed = true;
      }
      if (e.type === 'blur') changed = false;
    }
    sync(props);
    node.addEventListener('input', commit);
    node.addEventListener('blur', commit);
    return {
      update: sync,
      destroy() {
        node.removeEventListener('input', commit);
        node.removeEventListener('blur', commit);
      }
    };
  }
  function ink(color: string) {
    return parseInt(color.slice(1, 3), 16) * 299 +
      parseInt(color.slice(3, 5), 16) * 587 +
      parseInt(color.slice(5), 16) * 114 >
      148000
      ? '#173930'
      : '#ffffff';
  }
</script>

{#snippet link(j: number)}
  {@const l = page.links[j]}
  {#if l}
    {#if href}<a class="cta" href={href(l.to)}>{l.label} →</a>
    {:else}<button
        disabled={!follow && !editLink}
        class="cta"
        onclick={() => (editLink ? editLink(j) : follow?.(l.to))}
      >
        {l.label} →
      </button>{/if}
  {/if}
{/snippet}
<div class="site" class:phone>
  <div class="mast"><span></span>{page.name}</div>
  {#each page.blocks as b, i (i)}
    <section
      class:active={active === i}
      class:hero={b.kind === 'Hero'}
      style:background={b.color}
      style:color={ink(b.color)}
    >
      <div class="inside">
        {#if select}<button class="selector" onclick={() => select?.(i)}>{b.kind} · {i + 1}</button>{/if}
        {#if update}
          <div
            role="textbox"
            aria-label={'Heading ' + (i + 1)}
            tabindex="0"
            class="heading"
            contenteditable="plaintext-only"
            onfocus={() => select?.(i)}
            use:edit={{ i, key: 'heading', value: b.heading }}
          ></div>
          <div
            role="textbox"
            aria-label={'Description ' + (i + 1)}
            tabindex="0"
            class="copy"
            contenteditable="plaintext-only"
            onfocus={() => select?.(i)}
            use:edit={{ i, key: 'text', value: b.text }}
          ></div>
        {:else}
          <svelte:element this={i === 0 ? 'h1' : 'h2'} class="heading">{b.heading}</svelte:element>
          {#if b.text}<p class="copy">{b.text}</p>{/if}
        {/if}
        {#if b.kind === 'Articles'}
          {#await articles()}<small>Loading stories…</small>
          {:then items}
            <div class="stories">
              {#each items as a, k (k)}<article>
                  <img src={art[(k + 1) % 4]} alt="" /><strong>{a.title}</strong>
                  <p>{a.summary}</p>
                </article>{:else}<p>No public articles yet.</p>{/each}
            </div>
          {:catch}<p>
              {select
                ? 'No public feed. Allow public reads of title and summary on articles to show stories.'
                : 'Stories are unavailable.'}
            </p>{/await}
        {/if}
        {#if i === 0}{@render link(0)}{/if}
        {#if b.kind === 'Newsletter' && i > 0 && i === page.blocks.findIndex((part) => part.kind === 'Newsletter')}{@render link(
            1
          )}{/if}
      </div>
      {#if b.kind === 'Hero'}
        {#if b.image}
          {#await picture(b.image)}<span>Loading image…</span>{:then img}<img
              class="cover"
              src={img.src}
              alt={img.alt}
            />{:catch}<span>{select ? 'Image unavailable to public visitors.' : ''}</span>{/await}
        {:else}<img class="cover" src={art[index % 4]} alt="" />{/if}
      {/if}
    </section>
  {/each}
  {#each page.links as l, j (l.to + j)}{#if j > 0 && !(j === 1 && page.blocks.findIndex((part) => part.kind === 'Newsletter') > 0)}<div
        class="extra"
      >
        {@render link(j)}
      </div>{/if}{/each}
</div>

<style>
  .site {
    container-type: inline-size;
    margin: 0 auto;
    background: #fff;
    color: #19372e;
    max-width: 1280px;
    overflow: hidden;
    border-radius: 14px;
    overflow-wrap: anywhere;
  }
  .phone {
    max-width: 390px;
  }
  .mast {
    display: flex;
    gap: 9px;
    padding: 18px 5%;
    align-items: center;
    font: bold 21px Georgia;
  }
  .mast span {
    border-radius: 50%;
    width: 18px;
    height: 18px;
    background: #d96e44;
  }
  section {
    display: block;
    position: relative;
  }
  .hero {
    display: grid;
    grid-template-columns: 48% 52%;
  }
  .inside {
    padding: 5%;
    min-width: 0;
  }
  .hero .inside {
    padding: 15% 10%;
  }
  .cover {
    width: 100%;
    height: 100%;
    min-height: 35cqw;
    object-fit: cover;
  }
  .active {
    outline: 3px solid #8265fa;
    outline-offset: -3px;
  }
  .selector {
    position: absolute;
    left: 0;
    top: 0;
    padding: 4px 9px;
    background: #5844d9;
    color: white;
    border: 0;
    font-size: 11px;
    border-radius: 0 0 7px;
  }
  .heading {
    font: normal clamp(25px, 4cqw, 52px)/1.08 Georgia;
    letter-spacing: -0.04em;
    color: inherit;
    margin: 8px 0 14px;
  }
  .hero .heading {
    font-size: clamp(34px, 5.8cqw, 78px);
  }
  .copy {
    white-space: pre-wrap;
    margin: 10px 0 18px;
    font-size: clamp(14px, 1.65cqw, 18px);
  }
  [contenteditable]:hover {
    outline: 1px dashed #907afc;
  }
  .copy[contenteditable]:empty:before {
    content: 'Add text…';
    opacity: 0.65;
  }
  .cta {
    display: inline-block;
    background: #183c33;
    color: white;
    border-radius: 26px;
    border: 1px solid #ffffff85;
    padding: 11px 16px;
    font-size: 14px;
    text-decoration: none;
    white-space: normal;
  }
  .extra {
    display: inline-block;
    padding: 12px;
  }
  .stories {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
  }
  .stories img {
    width: 100%;
    height: 14cqw;
    object-fit: cover;
    border-radius: 9px;
  }
  .stories strong {
    display: block;
    font: normal clamp(18px, 2.5cqw, 32px) Georgia;
    margin-top: 8px;
  }
  @container (max-width:560px) {
    .hero {
      display: flex;
      flex-direction: column-reverse;
    }
    .cover {
      height: 185px;
    }
    .inside,
    .hero .inside {
      padding: 30px 22px;
    }
    .stories {
      grid-template-columns: 1fr;
    }
    .stories img {
      height: 160px;
    }
  }
</style>
