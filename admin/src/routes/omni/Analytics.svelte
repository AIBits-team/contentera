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
</script>

{#if clicks && !error}
  {@const report = clicks.report}
  <section class="card clicks" aria-label="Click tracking">
    <header>
      <h2>Link clicks</h2>
      <span>{clicks.enabled ? 'Tracking on' : 'Tracking off'}</span>
    </header>
    <strong data-testid="click-total">{report.total.toLocaleString()}</strong>
    <p>All time · {report.links} tracked {report.links === 1 ? 'delivery' : 'deliveries'}</p>
    <small>
      Counts visits to the Link field, including repeat visits and automated requests. Links pasted into the
      message are excluded.
    </small>
    {#if report.links}
      <div class="charts">
        {#each [{ name: 'Top posts by clicks', items: report.posts }, ...(showChannels ? [{ name: 'Top channels by clicks', items: report.channels.map( (c) => ({ ...c, label: channels.find((v) => v.id === c.id)?.name ?? 'Unavailable channel' }) ) }] : [])] as group (group.name)}
          <article>
            <h3>{group.name}</h3>
            {#each group.items as item (item.id)}
              <div class="metric"><span>{item.label}</span><b>{item.clicks.toLocaleString()}</b></div>
              <div class="track" aria-hidden="true">
                <i style:width={(100 * item.clicks) / Math.max(1, report.total) + '%'}></i>
              </div>
            {/each}
          </article>
        {/each}
      </div>
    {:else if clicks.enabled}<p>Include a link in a new post. Results appear after delivery.</p>{/if}
  </section>
{/if}
<header>
  <h2>Publishing activity</h2>
  <button disabled={busy} onclick={refresh}>Refresh activity</button>
</header>
{#if !busy && !error}<WeeklyPosts {posts} />{/if}
{#if busy}<p role="status">Loading activity…</p>
{:else if error}<p role="alert">{error}</p>
{:else if !posts.length}<p class="card">No posts yet. Create a post to see publishing activity here.</p>
{:else}
  <p class="muted">
    Based on the latest {posts.length} visible {posts.length === 1 ? 'post' : 'posts'} including drafts. Each post
    can target multiple channels.
  </p>
  <div class="charts">
    {#each [{ title: 'Posts by status', rows: statuses }, ...(showChannels ? [{ title: 'Posts by destination', rows: destinations }] : [])] as chart (chart.title)}
      <section class="card">
        <h3>{chart.title}</h3>
        {#each chart.rows as row (row.id)}
          <div><span>{row.label}</span><b>{row.n}</b></div>
          <div class="track" aria-hidden="true"><i style:width={(100 * row.n) / posts.length + '%'}></i></div>
        {:else}<p>No matching destinations.</p>{/each}
      </section>{/each}
  </div>{/if}

<style>
  header,
  section div {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .charts {
    display: grid;
    gap: var(--panel-gap);
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 20rem), 1fr));
  }
  section {
    padding: 24px;
    overflow-wrap: anywhere;
  }
  h3 {
    margin: 0 0 24px;
  }
  .track {
    margin: 8px 0 18px;
    background: var(--surface-2);
    border-radius: 12px;
  }
  i {
    background: var(--chart-1);
    height: 10px;
    border-radius: 12px;
  }
  span::first-letter {
    text-transform: uppercase;
  }
  .clicks {
    margin-bottom: var(--panel-gap);
  }
  .clicks strong {
    font-size: 40px;
    line-height: 1;
    letter-spacing: var(--tracking-heading);
    font-variant-numeric: tabular-nums;
  }
  .clicks header span {
    color: var(--link);
    background: var(--selected);
    border-radius: 24px;
    padding: 5px 10px;
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
  }
  .clicks .charts {
    display: grid;
    margin-top: 20px;
    align-items: start;
  }
  .clicks article {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .clicks .metric span {
    flex: 1;
  }
</style>
