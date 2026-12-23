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

<section class="card min-w-0">
  <header class="flex min-h-11 flex-wrap items-center justify-between gap-1.5">
    <h2 class="m-0 text-lg">Posts created</h2>
    <a class="rounded-[24px] bg-page px-2.5 py-1.25 text-xs font-label text-fg no-underline" href="/omni?view=analytics">Last 7 days</a>
  </header>
  <div class="mt-5.5 flex flex-nowrap items-end justify-between gap-1.5 border-b border-line-soft [background:repeating-linear-gradient(to_top,transparent_0_31px,var(--color-line-soft)_31px_32px)]">
    {#each days as d (d.date)}
      <div class="grid flex-1 justify-items-center gap-1.5 text-xs tabular-nums" title={d.date}>
        <b>{d.count}</b><i class="w-[77%] max-w-14.25 rounded-tl-[4px] rounded-tr-[4px] rounded-br-none rounded-bl-none bg-chart-1" style:height={Math.max(2, (d.count / max) * 105) + 'px'}></i>
      </div>
    {/each}
  </div>
  <div class="mt-1.5 mb-3.5 flex justify-between gap-1.5 text-xs text-muted">
    {#each days as d (d.date)}<span class="flex-1 text-center">{d.label}</span>{/each}
  </div>
  <small class="text-sm text-muted">Based on the latest {posts.length} visible posts, including drafts.</small>
</section>
