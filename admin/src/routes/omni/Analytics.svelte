<script lang="ts">
  import WeeklyPosts from '#lib/components/WeeklyPosts.svelte';
  import { onMount } from 'svelte';
  import { omni, type Post, type Channel, type ClickReport } from '#lib/omni.ts';
  import { describeError } from '#lib/api/index.ts';
  let { channels, showChannels }: { channels: Channel[]; showChannels: boolean } = $props();
  let clicks = $state<ClickReport>();
  let posts = $state<Post[]>([]),
    busy = $state(false),
    error = $state('');
  async function refresh() {
    busy = true;
    error = '';
    try {
      [posts, clicks] = await Promise.all([
        omni<Post[]>('posts', 'GET', undefined, { limit: '20', offset: '0' }),
        omni<ClickReport>('clicks')
      ]);
    } catch (e) {
      error = describeError(e);
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    void refresh();
  });
  const statuses = $derived(
    [...new Set(posts.map((p) => p.status))]
      .map((status) => ({
        id: status,
        label: status.replaceAll('_', ' '),
        n: posts.filter((p) => p.status === status).length
      }))
      .sort((a, b) => b.n - a.n)
  );
  const destinations = $derived(
    channels
      .map((c) => ({ id: c.id, label: c.name, n: posts.filter((p) => p.channel_ids.includes(c.id)).length }))
      .filter((c) => c.n)
      .sort((a, b) => b.n - a.n)
  );

  const headerClass = 'flex flex-wrap items-center justify-between gap-3';
  const trackClass = 'mx-0 mt-2 mb-4.5 flex flex-wrap items-center justify-between gap-3 rounded-md bg-page';
</script>

{#if clicks && !error}
  {@const report = clicks.report}
  <section class="card mb-5 p-6 wrap-anywhere" aria-label="Click tracking">
    <header class={headerClass}>
      <h2>Link clicks</h2>
      <span class="rounded-[24px] bg-selected px-2.5 py-1.25 text-xs font-label text-link first-letter:uppercase">{clicks.enabled ? 'Tracking on' : 'Tracking off'}</span>
    </header>
    <strong class="text-[40px] leading-[1] tracking-heading tabular-nums" data-testid="click-total">{report.total.toLocaleString()}</strong>
    <p>All time · {report.links} tracked {report.links === 1 ? 'delivery' : 'deliveries'}</p>
    <small>
      Counts visits to the Link field, including repeat visits and automated requests. Links pasted into the
      message are excluded.
    </small>
    {#if report.links}
      <div class="mt-5 grid grid-cols-[repeat(auto-fit,minmax(min(100%,20rem),1fr))] flex-wrap items-start justify-between gap-5">
        {#each [{ name: 'Top posts by clicks', items: report.posts }, ...(showChannels ? [{ name: 'Top channels by clicks', items: report.channels.map( (c) => ({ ...c, label: channels.find((v) => v.id === c.id)?.name ?? 'Unavailable channel' }) ) }] : [])] as group (group.name)}
          <article class="min-w-0 wrap-anywhere">
            <h3 class="mx-0 mt-0 mb-6">{group.name}</h3>
            {#each group.items as item (item.id)}
              <div class={headerClass}><span class="flex-1 first-letter:uppercase">{item.label}</span><b>{item.clicks.toLocaleString()}</b></div>
              <div class={trackClass} aria-hidden="true">
                <i class="h-2.5 rounded-md bg-chart-1" style:width={(100 * item.clicks) / Math.max(1, report.total) + '%'}></i>
              </div>
            {/each}
          </article>
        {/each}
      </div>
    {:else if clicks.enabled}<p>Include a link in a new post. Results appear after delivery.</p>{/if}
  </section>
{/if}
<header class={['mb-4', headerClass]}>
  <h2 class="m-0">Publishing activity</h2>
  <button disabled={busy} onclick={refresh}>Refresh activity</button>
</header>
{#if !busy && !error}<WeeklyPosts {posts} />{/if}
{#if busy}<p role="status">Loading activity…</p>
{:else if error}<p role="alert">{error}</p>
{:else if !posts.length}<p class="card mt-5">No posts yet. Create a post to see publishing activity here.</p>
{:else}
  <p class="text-muted">
    Based on the latest {posts.length} visible {posts.length === 1 ? 'post' : 'posts'} including drafts. Each post
    can target multiple channels.
  </p>
  <div class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,20rem),1fr))] gap-5">
    {#each [{ title: 'Posts by status', rows: statuses }, ...(showChannels ? [{ title: 'Posts by destination', rows: destinations }] : [])] as chart (chart.title)}
      <section class="card p-6 wrap-anywhere">
        <h3 class="mx-0 mt-0 mb-6">{chart.title}</h3>
        {#each chart.rows as row (row.id)}
          <div class={headerClass}><span class="first-letter:uppercase">{row.label}</span><b>{row.n}</b></div>
          <div class={trackClass} aria-hidden="true"><i class="h-2.5 rounded-md bg-chart-1" style:width={(100 * row.n) / posts.length + '%'}></i></div>
        {:else}<p>No matching destinations.</p>{/each}
      </section>{/each}
  </div>{/if}
