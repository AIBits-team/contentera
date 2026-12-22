<!-- What a list or page shows when it has nothing yet: what is missing and what to do next. -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';

  interface Props {
    title: string;
    description?: string;
    /** Usually one primary <Button>. */
    action?: Snippet;
    testid?: string;
  }

  let { title, description, action, testid }: Props = $props();
</script>

<div class="empty" data-testid={testid}>
  <span class="glyph"><Icon name="empty" /></span>
  <p class="title">{title}</p>
  {#if description}<p class="muted">{description}</p>{/if}
  {#if action}<div class="action">{@render action()}</div>{/if}
</div>

<style>
  .empty {
    text-align: center;
    padding: var(--space-6) var(--space-4);
    font-size: var(--text-md);
  }
  .glyph {
    display: inline-grid;
    place-items: center;
    width: 40px;
    height: 40px;
    margin-bottom: var(--space-3);
    border-radius: 50%;
    background: var(--selected);
    color: var(--link);
  }
  p {
    margin: 0;
  }
  .title {
    font-weight: var(--weight-strong);
    font-size: var(--text-md);
  }
  .muted {
    margin-top: var(--space-1);
  }
  .action {
    margin-top: var(--space-4);
  }
</style>
