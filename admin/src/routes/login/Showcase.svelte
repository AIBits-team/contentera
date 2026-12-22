<script lang="ts">
  import Icon from '#lib/components/Icon.svelte';
  import { onMount } from 'svelte';
  import { art } from '#lib/website/art.ts';
  const slides = [
    ['Website Studio', 'Design pages together with AI.'],
    ['AI Assistant', 'Turn a brief into a first draft.'],
    ['Content Manager', 'Review your stories and track publishing.']
  ];
  let index = $state(0);
  let paused = $state(true);
  onMount(() => {
    const media = matchMedia('(prefers-reduced-motion: reduce), (max-width: 850px)');
    const update = () => {
      paused = media.matches;
    };
    update();
    media.addEventListener('change', update);
    const id = setInterval(() => {
      if (!paused && !document.hidden) index = (index + 1) % slides.length;
    }, 7000);
    return () => {
      clearInterval(id);
      media.removeEventListener('change', update);
    };
  });
</script>

<aside aria-label="Contentera features">
  {#key index}
    <div class="scene" aria-hidden="true">
      {#if index === 0}
        <div class="window">
          <nav><strong>Cedar Trails</strong>Home <span>Tours</span> About</nav>
          <img src={art[0]} alt="" />
          <div class="copy">
            <span>Discover Kyoto<i></i><i></i><i></i><i></i></span><small>
              Walking tours through Japan’s ancient capital.
            </small>
          </div>
        </div>
        <div class="float format">
          <b>Heading</b><strong>B</strong><em>I</em><svg viewBox="0 0 24 24">
            <path d="M3 5H21M3 10H14M3 15H21M3 20H14" />
          </svg>
        </div>
        <div class="float ai">
          <Icon name="spark" />Ask AI
        </div>
        <svg class="pointer" viewBox="0 0 32 32"><path d="M3 2L28 17L17 19L12 29Z" /></svg>
      {:else if index === 1}
        <div class="window sample">
          <strong>AI Assistant</strong>
          <div class="bubble">Write an introduction to Kyoto’s gardens.</div>
          <div class="reply">
            <img src={art[1]} alt="" /><b>A quieter Kyoto</b>Follow mossy paths to hidden gardens, where
            the city slows to the sound of water.
          </div>
        </div>
      {:else}
        <div class="window sample">
          <strong>Articles</strong>
          {#each ['A weekend in Kyoto', 'Hidden gardens', 'The lake at dusk'] as article, i (article)}
            <div class="row">
              <img src={art[i]} alt="" />{article}<span>{['Published', 'In review', 'Draft'][i]}</span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/key}
  <div class="caption">
    <strong>{slides[index][0]}</strong>{slides[index][1]}
    <div class="controls">
      <button
        aria-label={paused ? 'Play illustrations' : 'Pause illustrations'}
        onclick={() => (paused = !paused)}
      >
        <svg viewBox="0 0 24 24">
          {#if paused}<path d="M7 4L20 12L7 20Z" />{:else}<path d="M8 5V19M16 5V19" />{/if}
        </svg>
      </button>
      {#each slides as slide, i (slide[0])}<button
          aria-label={'Show ' + slide[0]}
          aria-pressed={index === i}
          onclick={() => {
            paused = true;
            index = i;
          }}
        >
          <span></span>
        </button>{/each}
    </div>
  </div>
</aside>

<style>
  aside {
    position: relative;
    overflow: hidden;
    border-radius: var(--radius-hero);
    background: var(--ink);
    color: var(--ink-text);
    display: grid;
    place-items: center;
    min-height: 650px;
  }
  svg {
    width: 19px;
    height: 19px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
    vertical-align: middle;
  }
  .scene {
    width: 73%;
    max-width: 550px;
    position: relative;
    container-type: inline-size;
    margin-top: -2rem;
  }
  .window {
    box-shadow:
      0 28px 65px rgb(0 0 0 / 0.5),
      0 0 0 1px rgb(255 255 255 / 0.2);
    border-radius: 3.5cqw;
    background: #ffffff;
    color: #1d1d1f;
    overflow: hidden;
  }
  nav {
    display: flex;
    align-items: center;
    gap: 3cqw;
    padding: 3.6cqw 5cqw;
    font-size: 2.45cqw;
    font-weight: 550;
  }
  nav strong {
    margin-right: auto;
    font: bold 4cqw var(--display-font);
    letter-spacing: -0.18cqw;
  }
  img {
    width: 100%;
    display: block;
    height: 44cqw;
    object-fit: cover;
  }
  .copy {
    padding: 6cqw 7cqw 7cqw;
    font: bold 8.7cqw var(--display-font);
    letter-spacing: -0.4cqw;
  }
  .copy span {
    position: relative;
    display: inline-block;
    outline: 2px solid var(--accent);
    padding: 0.6cqw 1.5cqw;
    margin-left: -1.5cqw;
  }
  i {
    position: absolute;
    width: 2cqw;
    height: 2cqw;
    background: white;
    border: 1.5px solid var(--accent);
    left: -1.1cqw;
    top: -1.1cqw;
  }
  i:nth-child(even) {
    left: auto;
    right: -1.1cqw;
  }
  i:nth-child(n + 3) {
    top: auto;
    bottom: -1.1cqw;
  }
  .copy small {
    font: 3cqw/1.5 var(--font-sans);
    display: block;
    letter-spacing: 0;
    margin-top: 3cqw;
  }
  .pointer {
    position: absolute;
    bottom: 11cqw;
    left: 73%;
    width: 8cqw;
    height: 8cqw;
    fill: var(--accent);
    stroke: white;
    filter: drop-shadow(0 2px 3px rgb(0 0 0 / 0.25));
  }
  .float {
    display: flex;
    align-items: center;
    gap: 3.3cqw;
    background: white;
    color: #1d1d1f;
    position: absolute;
    border-radius: 2.6cqw;
    box-shadow: 0 12px 32px rgb(0 0 0 / 0.25);
    padding: 2.7cqw 3.6cqw;
    font-size: 3cqw;
    font-weight: 600;
  }
  .float :global(svg) {
    width: 4cqw;
    height: 4cqw;
  }
  .format {
    bottom: 31cqw;
    left: -7%;
    font-size: 3.6cqw;
  }
  .format b {
    font-size: 3cqw;
    border-right: 1px solid #e8e8ed;
    padding-right: 3cqw;
  }
  .ai {
    right: -7%;
    top: 21%;
    gap: 1.7cqw;
  }
  .ai :global(svg) {
    color: var(--accent);
  }
  .caption {
    position: absolute;
    bottom: 6%;
    text-align: center;
    font-size: 14px;
    color: var(--ink-muted);
  }
  .caption strong {
    display: block;
    color: white;
    font-size: 20px;
    letter-spacing: -0.5px;
    margin-bottom: 5px;
  }

  .caption {
    bottom: 3%;
  }
  .controls {
    display: flex;
    justify-content: center;
    align-items: center;
    margin-top: 8px;
  }
  .controls button {
    background: transparent;
    color: white;
    border: none;
    padding: 0;
    width: 36px;
    height: 36px;
    display: grid;
    place-items: center;
  }
  .controls button:hover {
    background: #ffffff22;
  }
  .controls button:focus-visible {
    outline-color: white;
  }
  .controls span {
    background: #ffffff99;
    width: 8px;
    height: 8px;
    border-radius: 5px;
  }
  .controls [aria-pressed='true'] span {
    background: white;
    width: 22px;
  }
  .sample {
    padding: 6cqw;
    font-size: 3cqw;
    background: white;
    color: #1d1d1f;
  }
  .sample strong {
    font-size: 5cqw;
  }
  .bubble {
    margin: 5cqw 0 4cqw auto;
    background: #e5f0ff;
    padding: 3cqw;
    border-radius: 3cqw;
    width: 85%;
  }
  .reply img {
    border-radius: 2cqw;
    height: 24cqw;
  }
  .reply b {
    display: block;
    font: bold 5cqw var(--display-font);
    margin: 3cqw 0 1cqw;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 3cqw;
    border-top: 1px solid #e8e8ed;
    padding: 4cqw 0;
    font-weight: 600;
  }
  .row:first-of-type {
    margin-top: 4cqw;
  }
  .row img {
    width: 20cqw;
    height: 13cqw;
    border-radius: 2cqw;
  }
  .row span {
    margin-left: auto;
    border-radius: 6cqw;
    background: #e5f0ff;
    padding: 1cqw 2cqw;
    font-size: 2.4cqw;
  }
  .row:first-of-type span {
    background: #e5f7ec;
    color: #146438;
  }
  .scene {
    max-width: clamp(370px, 58dvh, 550px);
    margin-top: -3rem;
  }
  @media (prefers-reduced-motion: no-preference) {
    .scene {
      animation: appear 0.4s ease-out;
    }
  }
  @keyframes appear {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
  @media (max-width: 850px) {
    aside {
      display: none;
    }
  }
</style>
