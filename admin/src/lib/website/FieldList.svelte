<!-- Controls for the settings that a theme describes in its theme.json. -->
<script lang="ts">
  import Field from '../components/kit/Field.svelte';
  import Segments from './Segments.svelte';
  import type { FieldValue, ThemeField } from './themes';
  let { fields, values, set }: { fields: Record<string, ThemeField>; values: Record<string, FieldValue>; set: (key: string, value: FieldValue) => void } = $props();
</script>

{#each Object.entries(fields) as [key, f] (key)}
  {#if f.type === 'switch'}
    <label class="m-0 flex items-center gap-2.5">
      <input class="m-0 size-5 flex-none" type="checkbox" checked={values[key] === true} onchange={(e) => set(key, e.currentTarget.checked)} />{f.label}
    </label>
  {:else if f.type === 'choice' && f.options!.length <= 3 && f.options!.join('').length <= 24}
    <div>
      <span class="mb-1.5 block text-sm font-label">{f.label}</span>
      <Segments label={f.label} options={f.options!.map((o) => [o, o])} value={String(values[key])} choose={(o) => set(key, o)} />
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
