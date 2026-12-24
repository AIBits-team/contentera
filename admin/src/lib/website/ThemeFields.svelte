<!-- The settings that only the website's theme has for an element. They come from its theme.json. -->
<script lang="ts">
  import Field from '../components/kit/Field.svelte';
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
    {#each Object.entries(section.fields) as [key, f] (key)}
      {#if f.type === 'switch'}
        <label class="m-0 flex items-center gap-2.5">
          <input class="m-0 size-5 flex-none" type="checkbox" checked={values[key] === true} onchange={(e) => set(key, e.currentTarget.checked)} />{f.label}
        </label>
      {:else if f.type === 'choice' && f.options!.length <= 3 && f.options!.join('').length <= 24}
        <div>
          <span class="mb-1.5 block text-sm font-label">{f.label}</span>
          <div class="flex gap-1 rounded-pill bg-line-soft p-1" role="group" aria-label={f.label}>
            {#each f.options! as option (option)}<button
                class="min-h-10 flex-1 rounded-pill border-0 bg-transparent px-2 py-1 text-sm text-fg-2 aria-pressed:bg-panel aria-pressed:text-link aria-pressed:shadow-card"
                aria-pressed={values[key] === option}
                onclick={() => set(key, option)}
              >
                {option}
              </button>{/each}
          </div>
        </div>
      {:else}
        <Field label={f.label}>
          {#snippet control(a)}
            {#if f.type === 'choice'}<select {...a} class="w-full" value={values[key]} onchange={(e) => set(key, e.currentTarget.value)}>
                {#each f.options! as option (option)}<option>{option}</option>{/each}
              </select>
            {:else if f.type === 'long'}<textarea {...a} class="w-full" rows="3" maxlength="2000" value={String(values[key])} onchange={(e) => set(key, e.currentTarget.value)}></textarea>
            {:else}<input {...a} class="w-full" maxlength="2000" value={values[key]} onchange={(e) => set(key, e.currentTarget.value)} />{/if}
          {/snippet}
        </Field>
      {/if}
    {/each}
  </div>
{/if}
