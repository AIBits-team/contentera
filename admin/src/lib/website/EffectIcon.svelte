<!--
  A small moving picture of one animation effect, for the buttons of the animation picker. It is a clear
  picture at rest and acts out the effect while its button is pointed at, focused or just chosen.
  `--try` names the keyframes of a part, see styles/effects.css. Decorative: the button has the name.
-->
<script lang="ts">
  import type { Effect } from './motion';
  let { effect }: { effect: Effect | 'none' } = $props();
  const id = $props.id();
</script>

<svg
  class="effect-icon block size-7 flex-none"
  viewBox="0 0 24 24"
  aria-hidden="true"
  focusable="false"
  fill="none"
  stroke="currentColor"
  stroke-width="1.75"
  stroke-linecap="round"
  stroke-linejoin="round"
>
  {#if effect === 'none'}
    <rect x="4" y="4" width="16" height="16" rx="4" />
    <path d="M8.5 15.5l7-7" />
  {:else if effect === 'fade'}
    <linearGradient id="{id}-fade" x1="0" y1="0" x2="1" y2="0">
      <stop stop-color="currentColor" stop-opacity="0" />
      <stop offset="1" stop-color="currentColor" />
    </linearGradient>
    <rect x="4" y="4" width="16" height="16" rx="4" opacity=".35" />
    <rect style="--try: try-fade" x="4" y="4" width="16" height="16" rx="4" fill="url(#{id}-fade)" stroke="none" />
  {:else if effect === 'slide'}
    <path style="--try: try-trail" d="M8 18v1.5M12 18v3M16 18v1.5" opacity=".45" />
    <rect style="--try: try-slide" x="6" y="3" width="12" height="11.5" rx="3" fill="currentColor" stroke="none" />
  {:else if effect === 'zoom'}
    <rect style="--try: try-zoom" x="8" y="8" width="8" height="8" rx="2.25" fill="currentColor" stroke="none" />
    <path style="--try: try-spread" d="M15.5 3.5h5v5M8.5 20.5h-5v-5M20.5 3.5l-3 3M3.5 20.5l3-3" />
  {:else if effect === 'focus'}
    <path style="--try: try-frame" d="M3.5 8V6A2.5 2.5 0 0 1 6 3.5h2M16 3.5h2A2.5 2.5 0 0 1 20.5 6v2M20.5 16v2a2.5 2.5 0 0 1-2.5 2.5h-2M8 20.5H6A2.5 2.5 0 0 1 3.5 18v-2" />
    <!-- Two unsharp copies meet in the middle. Safari has no blur for a part of a drawing. -->
    <g fill="currentColor" stroke="none">
      <circle style="--try: try-ghost-left" cx="12" cy="12" r="4" opacity="0" />
      <circle style="--try: try-ghost-right" cx="12" cy="12" r="4" opacity="0" />
      <circle style="--try: try-sharp" cx="12" cy="12" r="4" />
    </g>
  {:else if effect === 'flip'}
    <path d="M2.5 12h1M20.5 12h1" />
    <path d="M7 15h10l1.6 4.4a1 1 0 0 1-.9 1.1H6.3a1 1 0 0 1-.9-1.1z" opacity=".45" />
    <path style="--try: try-flip" d="M7 9.5h10l1.8-5a1.2 1.2 0 0 0-1.1-1.5H6.3a1.2 1.2 0 0 0-1.1 1.5z" fill="currentColor" />
  {:else if effect === 'reveal'}
    <path d="M4 6h16M4 12h16M4 18h16" opacity=".3" />
    <path style="--try: try-line-1" d="M4 6h16" pathLength="1" stroke-dasharray="1 2" />
    <path style="--try: try-line-2" d="M4 12h10.5" pathLength="1" stroke-dasharray="1 2" />
    <path style="--try: try-line-3" d="M4 18h5" pathLength="1" stroke-dasharray="1 2" />
  {:else if effect === 'count'}
    <clipPath id="{id}-count"><rect x="3" y="4.5" width="18" height="15" /></clipPath>
    <rect x="3" y="3.5" width="18" height="17" rx="4" />
    <g clip-path="url(#{id}-count)">
      <g style="--try: try-count">
        <path d="M7.8 41.4l1.7-1.4v8M7.3 25.8c.4-2.4 4-2.3 4 .1 0 1.7-2.4 2.9-4 6.1h4.2M7.3 8.9c.9-1.6 4-1.2 4 1.1 0 1.3-1 2-2 2 1.2 0 2.2.8 2.2 2.1 0 2.4-3.4 2.7-4.4.9" />
      </g>
    </g>
    <path d="M14.5 10.5l1.75-1.75L18 10.5M16.25 8.75v6.5" />
  {:else if effect === 'float'}
    <path style="--try: try-shadow" d="M8 20.5h8" opacity=".45" />
    <rect style="--try: try-float" x="6" y="4" width="12" height="12" rx="3" fill="currentColor" stroke="none" />
  {:else}
    <clipPath id="{id}-view"><rect x="3" y="4" width="18" height="16" rx="4" /></clipPath>
    <g clip-path="url(#{id}-view)" fill="currentColor" stroke="none">
      <path style="--try: try-far" d="M0 32V15l7-7 5 5 3-3 9 8v14z" opacity=".35" />
      <path style="--try: try-near" d="M0 32V19c4-3.5 8-3.5 12-1s8 1.5 12-1v15z" />
    </g>
    <rect x="3" y="4" width="18" height="16" rx="4" />
  {/if}
</svg>
