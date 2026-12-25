<!-- The settings that only the website's theme has for an element. They come from its theme.json. -->
<script lang="ts">
  import FieldList from './FieldList.svelte';
  import type { Block } from './site';
  import { valuesFor, type FieldValue, type ThemeManifest, type ThemeSection } from './themes';
  let { block, manifest, section, save }: { block: Block; manifest: ThemeManifest; section: ThemeSection; save: (b: Block) => void } = $props();
  const values = $derived(valuesFor(section, block.themed?.[manifest.id]));
  function set(key: string, value: FieldValue) {
    const mine = { ...block.themed?.[manifest.id], [key]: value };
    save({ ...block, themed: { ...block.themed, [manifest.id]: mine } });
  }
</script>

{#if Object.keys(section.fields).length}
  <div class="my-4 flex flex-col gap-3.5 border-t border-line-soft pt-4" role="group" aria-label={'Only in ' + manifest.name}>
    <b class="text-md font-semibold">Only in {manifest.name}</b>
    <FieldList fields={section.fields} {values} {set} />
  </div>
{/if}
