<script lang="ts">
  import Art from './Art.svelte';
  import { picture } from './delivery';
  import { youtube } from './behaviors';
  import { youtubeVideo } from './video';
  import type { Block } from './site';
  let { block, editing = false }: { block: Block; editing?: boolean } = $props();
  const o = $derived(block.settings ?? {});
  const video = $derived(youtubeVideo(o.url));
  const run = (node: HTMLElement) => (editing ? undefined : youtube(node));
</script>

{#snippet poster()}
  {#if block.image}{#await picture(block.image) then img}<img
        src={img.src}
        srcset={img.srcset}
        sizes={img.srcset && '(max-width:900px) 100vw, 900px'}
        loading={img.srcset ? 'lazy' : undefined}
        alt=""
      />{:catch}<span></span>{/await}{:else}<Art n={1} />{/if}
  <span class="play">
    <svg aria-hidden="true" viewBox="0 0 24 24" width="30" height="30"><path fill="currentColor" d="M8 5v14l11-7z" /></svg>
  </span>
{/snippet}

{#if !video}<p>{editing ? 'Add a YouTube address in Settings.' : 'This video is unavailable.'}</p>
{:else}
  {#key video.id + video.start + editing}
    <div
      class={'player ratio-' + (o.ratio ?? '16:9').replace(':', '-')}
      data-video={video.id}
      data-start={video.start || undefined}
      data-title={block.heading}
      use:run
    >
      {#if editing}<div class="poster">{@render poster()}</div>
      {:else}<a
          class="poster"
          href={'https://www.youtube.com/watch?v=' + video.id + (video.start ? '&t=' + video.start + 's' : '')}
          target="_blank"
          rel="noopener"
          aria-label={'Play video: ' + block.heading}
        >
          {@render poster()}
        </a>{/if}
    </div>
  {/key}
  <small>Pressing play loads the video from YouTube.</small>
{/if}

<style>
  .player {
    position: relative;
    margin-top: 24px;
    aspect-ratio: 16/9;
    border-radius: var(--round);
    overflow: hidden;
    background: #000;
  }
  .ratio-4-3 {
    aspect-ratio: 4/3;
  }
  .ratio-1-1 {
    aspect-ratio: 1;
  }
  .ratio-9-16 {
    aspect-ratio: 9/16;
    max-width: 400px;
    margin-inline: auto;
  }
  .player .poster,
  .player :global(iframe) {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
    border: 0;
  }
  .poster img,
  .poster :global(svg:not(.play svg)) {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .play {
    position: absolute;
    inset: 0;
    margin: auto;
    display: grid;
    place-items: center;
    width: 72px;
    height: 72px;
    border-radius: 50%;
    background: #000000c7;
    color: #fff;
    transition: scale 0.15s;
  }
  .poster:hover .play {
    scale: 1.06;
  }
  @media (prefers-reduced-motion: reduce) {
    .play {
      transition: none;
    }
  }
  small {
    display: block;
    margin-top: 8px;
    opacity: 0.8;
  }
</style>
