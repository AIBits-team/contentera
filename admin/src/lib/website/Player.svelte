<script lang="ts">
  import Art from './Art.svelte';
  import { picture } from './delivery';
  import { embed } from './behaviors';
  import { youtubeVideo, vimeoVideo } from './video';
  import { mapLink, parsePlace } from './places';
  import type { Block } from './site';
  let { block, editing = false }: { block: Block; editing?: boolean } = $props();
  const o = $derived(block.settings ?? {});
  const map = $derived(block.kind === 'Map');
  /** Where the cover leads, what the script needs to open it in place, and what visitors should know. */
  const source = $derived.by(() => {
    if (block.kind === 'Map') {
      const place = parsePlace(o.place);
      return place && { link: mapLink(place), data: { 'data-lat': place.lat, 'data-lon': place.lon } };
    }
    if (block.kind === 'Vimeo') {
      const video = vimeoVideo(o.url);
      return (
        video && {
          link: 'https://vimeo.com/' + video.id + (video.secret ? '/' + video.secret : ''),
          data: { 'data-vimeo': video.id, 'data-secret': video.secret || undefined }
        }
      );
    }
    const video = youtubeVideo(o.url);
    return (
      video && {
        link: 'https://www.youtube.com/watch?v=' + video.id + (video.start ? '&t=' + video.start + 's' : ''),
        data: { 'data-video': video.id, 'data-start': video.start || undefined }
      }
    );
  });
  const service = $derived(map ? 'OpenStreetMap' : block.kind);
  const ratio = $derived(
    {
      '16:9': 'site:aspect-[16/9]',
      '4:3': 'site:aspect-[4/3]',
      '1:1': 'site:aspect-square',
      '9:16': 'site:aspect-[9/16] site:max-w-[400px] site:mx-auto'
    }[o.ratio ?? '16:9']
  );
  const cover = 'poster site:group site:absolute site:inset-0 site:block site:w-full site:h-full';
  const run = (node: HTMLElement) => (editing ? undefined : embed(node));
</script>

{#snippet poster()}
  {#if block.image}{#await picture(block.image) then img}<img
        class="site:block site:w-full site:h-full site:object-cover"
        src={img.src}
        srcset={img.srcset}
        sizes={img.srcset && '(max-width:900px) 100vw, 900px'}
        loading={img.srcset ? 'lazy' : undefined}
        alt=""
      />{:catch}<span></span>{/await}{:else}<Art n={1} />{/if}
  {#if map}<span class="site:absolute site:inset-0 site:m-auto site:w-max site:h-max site:px-6 site:py-3 site:rounded-[99px] site:bg-[#000000c7] site:text-[#fff] site:font-[600]">Show map</span>{:else}<span class="play site:absolute site:inset-0 site:m-auto site:grid site:place-items-center site:size-18 site:rounded-full site:bg-[#000000c7] site:text-[#fff] site:transition-[scale] site:duration-150 site:ease-[ease] site:motion-reduce:transition-none site:group-hover:scale-106">
      <svg aria-hidden="true" viewBox="0 0 24 24" width="30" height="30">
        <path fill="currentColor" d="M8 5v14l11-7z" />
      </svg>
    </span>{/if}
{/snippet}

{#if !source}<p>
    {editing
      ? map
        ? 'Add a map link in Settings.'
        : 'Add a ' + service + ' address in Settings.'
      : map
        ? 'This map is unavailable.'
        : 'This video is unavailable.'}
  </p>
{:else}
  {#key source.link + editing}
    <div
      class={['player site:relative site:mt-6 site:rounded-theme site:overflow-hidden site:bg-[#000] site:[&_iframe]:absolute site:[&_iframe]:inset-0 site:[&_iframe]:block site:[&_iframe]:w-full site:[&_iframe]:h-full site:[&_iframe]:border-0', ratio]}
      data-embed
      {...source.data}
      data-title={block.heading}
      use:run
    >
      {#if editing}<div class={cover}>{@render poster()}</div>
      {:else}<a
          class={cover}
          data-open
          href={source.link}
          target="_blank"
          rel="noopener"
          aria-label={(map ? 'Show map: ' : 'Play video: ') + block.heading}
        >
          {@render poster()}
        </a>{/if}
    </div>
  {/key}
  <small class="site:block site:mt-2 site:opacity-80">
    {map ? 'Opening the map loads it from OpenStreetMap.' : 'Pressing play loads the video from ' + service + '.'}
  </small>
{/if}
