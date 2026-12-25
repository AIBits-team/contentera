<!-- The button in the header that changes between the light and the dark version. Published pages run lookswitch.ts for it. -->
<script lang="ts">
  import { moon, switchName } from './lookswitch';
  let { flip, dark = false, last = false }: {
    /** In Studio, shows the other version. */
    flip?: () => void;
    dark?: boolean;
    /** Nothing before it fills the row. */
    last?: boolean;
  } = $props();
</script>

<button
  type="button"
  data-look-switch
  class={[
    'site:grid site:place-items-center site:flex-none site:size-11 site:m-0 site:p-0 site:border-0 site:rounded-full site:bg-transparent site:text-inherit site:cursor-pointer site:hover:bg-[#80808022] site:noscript:hidden site:supports-[not(color:light-dark(red,red))]:hidden',
    last && 'site:ml-auto'
  ]}
  aria-label={switchName.en}
  aria-pressed={dark}
  onclick={flip}
>
  <svg class="site:block" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={moon} /></svg>
</button>
