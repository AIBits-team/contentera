<!-- The stops of a day, which visitors tick off. Nothing is saved or sent. -->
<script>
  let { stops, lines, left, done } = $props();
  let ticked = $state([]);
  const open = $derived(stops.length - ticked.length);
</script>

<p class="quiet" role="status">{open ? left + ': ' + open : done}</p>
<ol class={['lines', lines]}>
  {#each stops as { time, name, rest, url }, i (i)}
    <li class:ticked={ticked.includes(i)}>
      <input type="checkbox" aria-label={name} value={i} bind:group={ticked} />
      <b>{time}</b>
      <div>
        <h3>{#if url}<a href={url}>{name}</a>{:else}{name}{/if}</h3>
        {#if rest}<p class="quiet">{rest}</p>{/if}
      </div>
    </li>
  {/each}
</ol>

<style>
  .lines { margin-top: 8px; }
  li { display: grid; grid-template-columns: 24px 60px minmax(0, 1fr); gap: 12px; align-items: baseline; }
  b { color: var(--theme-main); font-weight: 500; font-variant-numeric: tabular-nums; }
  input { width: 24px; height: 24px; margin: 0; align-self: start; accent-color: var(--theme-main); }
  .ticked h3 { text-decoration: line-through; }
</style>
