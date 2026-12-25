<!--
  Several lines of text with a label that is always visible. Built on Field. Tab moves out of the
  field: nothing here captures it.
-->
<script lang="ts">
  import type { HTMLTextareaAttributes } from 'svelte/elements';
  import Field from './Field.svelte';

  type Props = {
    label: string;
    value?: string;
    /** Visible rows before the field scrolls. */
    rows?: number;
    hint?: string;
    error?: string | null;
    required?: boolean;
    disabled?: boolean;
    id?: string;
  } & Omit<HTMLTextareaAttributes, 'value' | 'id'>;

  let {
    label,
    value = $bindable(''),
    rows = 3,
    hint,
    error = null,
    required = false,
    disabled = false,
    id,
    ...rest
  }: Props = $props();
</script>

<Field {label} {hint} {error} {required} {id}>
  {#snippet control(a)}<textarea {...rest} {...a} {rows} {disabled} bind:value></textarea>{/snippet}
</Field>
