<!-- Type the prices of the models in use, for a contract of your own or a model without a known price. -->
<script lang="ts">
  import { amount, setModels, type Connection } from '#lib/ai-models.ts';
  import { describeError } from '#lib/api/errors.ts';
  import { Alert, Button, Dialog } from '#lib/components/kit/index.ts';

  let { connections, onclose, onsaved }: { connections: Connection[]; onclose: () => void; onsaved: () => void } = $props();

  interface Row { connection: string; from: string; model: string; name: string; input: string; cached: string; output: string }
  // svelte-ignore state_referenced_locally
  let rows = $state<Row[]>(connections.filter((c) => c.billing === 'per_token').flatMap((c) => c.models.filter((m) => m.enabled).map((m) => ({
    connection: c.id, from: c.name, model: m.model, name: m.name,
    input: m.price?.input ?? '', cached: m.price?.cached_input ?? '', output: m.price?.output ?? ''
  }))));
  const text = (r: Row) => [r.input, r.cached, r.output].join('|');
  const before = rows.map(text);

  let failed = $state('');
  let busy = $state(false);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    const changed = rows.filter((r, i) => text(r) !== before[i]);
    if (changed.some((r) => !r.input.trim() || !r.output.trim())) {
      failed = 'A price needs both amounts: what you send and what it writes.';
      return;
    }
    busy = true;
    failed = '';
    try {
      for (const id of new Set(changed.map((r) => r.connection))) {
        await setModels(id, changed.filter((r) => r.connection === id).map((r) => ({
          model: r.model,
          price: { input: amount(r.input), output: amount(r.output), ...(r.cached.trim() && { cached_input: amount(r.cached) }) }
        })));
      }
      onsaved();
      onclose();
    } catch (e) {
      failed = describeError(e);
    } finally {
      busy = false;
    }
  }

  const SIDES = [['input', 'You send'], ['cached', 'Sent again'], ['output', 'It writes']] as const;
</script>

<Dialog open title="Edit prices" size="lg" {onclose} testid="edit-prices">
  <form id="edit-prices" class="grid gap-4" onsubmit={save}>
    <p class="m-0 text-muted">
      US dollars for 1 million tokens. A price you type stays until you change it. "Sent again" is the lower price some providers ask for
      text they have just read. Leave it empty if you do not know it.
    </p>
    {#if failed}<Alert tone="danger" flush>{failed}</Alert>{/if}
    <div>
      {#each rows as r, i (`${r.connection}/${r.model}`)}
        <fieldset class="m-0 flex min-w-0 flex-wrap items-end gap-x-4 gap-y-2 border-0 border-t border-line-soft px-0 py-3">
          <legend class="sr-only">{r.name}, {r.from}</legend>
          <div class="min-w-44 flex-1 wrap-anywhere" aria-hidden="true"><b class="font-medium">{r.name}</b><span class="block text-sm text-muted">{r.from}</span></div>
          <div class="flex gap-3">
            {#each SIDES as [side, label] (side)}
              <label class="grid gap-1 text-sm font-normal text-muted">
                {label}<input class="w-24 text-right tabular-nums" type="text" inputmode="decimal" autocomplete="off" bind:value={rows[i][side]} />
              </label>
            {/each}
          </div>
        </fieldset>
      {/each}
    </div>
  </form>
  {#snippet footer()}
    <Button variant="link" disabled={busy} onclick={onclose}>Cancel</Button>
    <Button type="submit" form="edit-prices" variant="primary" {busy}>Save</Button>
  {/snippet}
</Dialog>
