<script lang="ts">
  const id = $props.id();
</script>

<svg aria-hidden="true" viewBox="0 0 480 280" preserveAspectRatio="xMidYMid meet">
  <defs>
    <linearGradient {id} x2="95%" y2="60%">
      {#each ['#101827', '#1740a0', '#d7f5ff', '#0071e3', '#101827', '#1740a0', '#d7f5ff'] as color, i (i)}
        <stop offset={[0, 0.27, 0.39, 0.46, 0.61, 0.81, 0.96][i]} stop-color={color} />{/each}
    </linearGradient>
  </defs>
  <g stroke={'url(#' + id + ')'} stroke-width="1.8" fill="none">
    {#each Array.from({ length: 86 }, (_, i) => i) as i (i)}{@const t = i / 85}
      <ellipse
        cx={215 + 65 * t}
        cy={145 - 24 * t}
        rx={58 + 69 * t}
        ry="185"
        transform={'rotate(' + (29 + 62 * t) + ' 245 140)'}
        opacity={0.28 + 0.62 * t}
      />
    {/each}
  </g>
</svg>

<style>
  svg {
    display: block;
    width: 100%;
    height: 100%;
  }
</style>
