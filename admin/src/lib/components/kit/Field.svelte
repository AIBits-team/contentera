<!--
  A labelled form control. The control comes from the `control` snippet, which receives the
  attributes to spread on it, so the label, hint and error are always wired up:

    <Field label="Name" hint="Shown to editors" {error}>
      {#snippet control(a)}<input {...a} bind:value={name} />{/snippet}
    </Field>
-->
<script lang="ts" module>
  export interface ControlAttrs {
    id: string;
    'aria-describedby': string | undefined;
    'aria-invalid': 'true' | undefined;
    required: boolean | undefined;
  }
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    label: string;
    hint?: string;
    error?: string | null;
    required?: boolean;
    /** Use an id you already have (for tests or external labels); default is a generated one. */
    id?: string;
    control: Snippet<[ControlAttrs]>;
  }

  let { label, hint, error = null, required = false, id, control }: Props = $props();

  const uid = $props.id();
  const controlId = $derived(id ?? `${uid}-control`);
  const hintId = $derived(`${controlId}-hint`);
  const errorId = $derived(`${controlId}-error`);
  const attrs = $derived<ControlAttrs>({
    id: controlId,
    'aria-describedby': [hint ? hintId : null, error ? errorId : null].filter(Boolean).join(' ') || undefined,
    'aria-invalid': error ? 'true' : undefined,
    required: required || undefined
  });
</script>

<div class="field">
  <label for={controlId}>{label}{#if required}<span class="req" aria-hidden="true"> *</span>{/if}</label>
  {@render control(attrs)}
  {#if hint}<p class="hint" id={hintId}>{hint}</p>{/if}
  {#if error}<p class="field-error" id={errorId}>{error}</p>{/if}
</div>

<style>
  .field {
    display: grid;
    gap: var(--space-1);
  }
  .req {
    color: var(--danger-fg);
  }
  .hint {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .field :global(.field-error) {
    margin: 0;
  }
</style>
