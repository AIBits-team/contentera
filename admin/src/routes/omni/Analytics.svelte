<script lang="ts">
  import WeeklyPosts from '#lib/components/WeeklyPosts.svelte';
  import { onMount } from 'svelte';
  import { omni, type Post, type Channel } from '#lib/omni.ts';
  import { describeError } from '#lib/api/index.ts';
  let { channels, showChannels }: { channels: Channel[]; showChannels: boolean } = $props();
  let posts = $state<Post[]>([]),
    busy = $state(false),
    error = $state('');
  async function refresh() {
    busy = true;
    error = '';
    try {
      posts = await omni<Post[]>('posts', 'GET', undefined, { limit: '20', offset: '0' });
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

<header>
  <h2>Publishing activity</h2>
  <button disabled={busy} onclick={refresh}>Refresh activity</button>
</header>
{#if !busy && !error}<WeeklyPosts {posts}/>{/if}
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
    gap: 18px;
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
    background: var(--accent);
    height: 10px;
    border-radius: 12px;
  }
  span::first-letter {
    text-transform: uppercase;
  }
</style>
