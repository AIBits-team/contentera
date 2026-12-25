<!--
  A range control with its value shown beside the label. Arrow keys, Home and End work as the
  browser provides them. Pair it with a number field when the value has to be exact.
-->
<script lang="ts">
  interface Props {
    label: string;
    value: number;
    min?: number;
    max?: number;
    step?: number;
    /** Shown after the value in the output. */
    unit?: string;
    disabled?: boolean;
    id?: string;
  }

  let {
    label,
    value = $bindable(0),
    min = 0,
    max = 100,
    step = 1,
    unit = 'px',
    disabled = false,
    id
  }: Props = $props();

  const uid = $props.id();
  const inputId = $derived(id ?? `${uid}-range`);
</script>

<div class="grid max-w-80 gap-2">
  <label for={inputId}>{label}</label>
  <input type="range" id={inputId} {min} {max} {step} {disabled} bind:value class="min-h-11 w-full accent-accent" />
  <output for={inputId} class="text-xs font-label text-muted tabular-nums">{value} {unit}</output>
</div>
