<script lang="ts">
  import type { Post } from '#lib/omni.ts';
  let { posts }: { posts: Post[] } = $props();
  const days = $derived.by(() => {
    const now = new Date();
    return Array.from({ length: 7 }, (_, i) => {
      const date = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 6 + i);
      const count = posts.filter((p) => new Date(p.created_at).toDateString() === date.toDateString()).length;
      return {
        date: date.toLocaleDateString(),
        label: date.toLocaleDateString(undefined, { weekday: 'short' }),
        count
      };
    });
  });
  const max = $derived(Math.max(1, ...days.map((d) => d.count)));
</script>

<section class="card">
  <header>
    <h2>Posts created</h2>
    <a href="/omni?view=analytics">Last 7 days</a>
  </header>
  <div class="bars">
    {#each days as d (d.date)}
      <div title={d.date}>
        <b>{d.count}</b><i style:height={Math.max(2, (d.count / max) * 105) + 'px'}></i><span>{d.label}</span>
      </div>
    {/each}
  </div>
  <small>Based on the latest {posts.length} visible posts, including drafts.</small>
</section>

<style>
  section {
    min-width: 0;
  }
  header,
  .bars {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    flex-wrap: wrap;
  }
  h2 {
    font-size: var(--text-lg);
    margin: 0;
  }
  header {
    min-height: var(--hit-min);
  }
  a {
    color: var(--text);
    text-decoration: none;
    background: var(--surface-2);
    border-radius: 24px;
    padding: 5px 10px;
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
  }
  .bars {
    align-items: flex-end;
    flex-wrap: nowrap;
    margin: 22px 0 14px;
    background: repeating-linear-gradient(to top, transparent 0 31px, var(--border-soft) 31px 32px);
  }
  .bars div {
    display: grid;
    gap: 6px;
    justify-items: center;
    flex: 1;
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
  i {
    width: 77%;
    max-width: 57px;
    background: var(--chart-1);
    border-radius: 4px 4px 0 0;
  }
  small {
    font-size: var(--text-sm);
  }
  small,
  span {
    color: var(--text-muted);
  }
</style>
