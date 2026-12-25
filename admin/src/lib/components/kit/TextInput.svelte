<!--
  A single line of text with a label that is always visible: never a placeholder. Built on Field,
  so the label, hint and error are wired to the input.
-->
<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements';
  import Field from './Field.svelte';

  type Props = {
    label: string;
    value?: string;
    type?: 'text' | 'email' | 'url' | 'search' | 'tel' | 'number';
    hint?: string;
    error?: string | null;
    required?: boolean;
    disabled?: boolean;
    id?: string;
  } & Omit<HTMLInputAttributes, 'value' | 'type' | 'id'>;

  let {
    label,
    value = $bindable(''),
    type = 'text',
    hint,
    error = null,
    required = false,
    disabled = false,
    id,
    ...rest
  }: Props = $props();
</script>

<Field {label} {hint} {error} {required} {id}>
  {#snippet control(a)}<input {...rest} {...a} {type} {disabled} bind:value />{/snippet}
</Field>
