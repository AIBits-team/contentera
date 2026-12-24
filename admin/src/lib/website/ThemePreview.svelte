<!-- What a theme looks like, in small: its own picture, or the standard design in the colors of the website. -->
<script lang="ts">
  let { picture, paper = '#ffffff', ink = '#1a4034', accent = '#1a5a48' }: { picture?: string; paper?: string; ink?: string; accent?: string } = $props();
</script>

{#if picture}<img class="block aspect-[1.85] w-full object-cover object-top" src={picture} alt="" />
{:else}
  <svg class="block aspect-[1.85] w-full" viewBox="0 0 370 200" aria-hidden="true">
    <rect width="370" height="200" fill={paper} />
    <rect x="22" y="18" width="62" height="8" rx="4" fill={ink} />
    <g fill={ink} opacity=".35"><rect x="262" y="19" width="34" height="6" rx="3" /><rect x="312" y="19" width="34" height="6" rx="3" /></g>
    <g fill={ink}><rect x="22" y="58" width="150" height="14" rx="5" /><rect x="22" y="78" width="104" height="14" rx="5" /></g>
    <rect x="22" y="103" width="138" height="6" rx="3" fill={ink} opacity=".35" />
    <rect x="22" y="122" width="62" height="20" rx="10" fill={accent} />
    <rect x="204" y="50" width="142" height="96" rx="12" fill={accent} opacity=".22" />
    <g fill={ink} opacity=".1"><rect x="22" y="166" width="100" height="50" rx="10" /><rect x="135" y="166" width="100" height="50" rx="10" /><rect x="248" y="166" width="98" height="50" rx="10" /></g>
  </svg>
{/if}
