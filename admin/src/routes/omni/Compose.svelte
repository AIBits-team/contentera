<script lang="ts">
  import { untrack } from 'svelte';
  import { Alert, Button, Badge, EmptyState } from '#lib/components/kit/index.ts';
  import { describeError } from '#lib/api/index.ts';
  import { isoToLocalInput, localInputToIso, formatTimestamp } from '#lib/datetime.ts';
  import { limit, omni, type Channel, type Post } from '#lib/omni.ts';
  import { t } from '#lib/overview.ts';
  let { connect, trackingBase, channels, editing, submitted, source }: {
    connect?: () => void; trackingBase?:string|null; channels: Channel[]; editing?: Post; submitted: (post: Post) => void; source: Pick<URLSearchParams, 'get'>;
  } = $props();
  const original = untrack(() => editing);
  let message = $state(original?.body ?? '');
  let link = $state(original?.link ?? '');
  let image = $state(original?.media[0]?.url ?? '');
  let alt = $state(original?.media[0]?.alt ?? '');
  let ids = $state([...(original?.channel_ids ?? [])]);
  let when = $state(original?.publish_at ? isoToLocalInput(original.publish_at) : '');
  let error = $state('');
  let busy = $state(false);
  const collection = $derived(original ? original.source_collection : source.get('collection'));
  const item = $derived(original ? original.source_item : source.get('item'));
  const active = $derived(channels.filter(c => c.status === 'active'));
  const targets = $derived(active.filter(c => ids.includes(c.id)));
  const preview = $derived([message.trim(),link.trim()].filter(Boolean).join('\n\n'));
  const time = $derived(when ? localInputToIso(when) : null);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    if (when && (!time || Date.parse(time) <= Date.now())) {
      error = t('Choose a future time or clear the schedule for delivery after approval.');
      return;
    }
    busy = true;
    error = '';
    try {
      const data = {
        body: message.trim(), channel_ids: targets.map(c => c.id), link: link.trim() || null,
        media: image.trim() ? [{ url: image.trim(), alt: alt.trim() || null }] : [],
        publish_at: time
      };
      const post = original ? await omni<Post>('posts/' + original.id, 'PATCH', data)
        : await omni<Post>('posts', 'POST', { ...data, ...(collection && item ? { source_collection: collection, source_item: item } : {}) });
      message = link = image = alt = when = '';
      ids = [];
      submitted(post);
    } catch (e) { error = describeError(e); }
    finally { busy = false; }
  }
</script>

{#if !active.length}
  <EmptyState title={t('No active channels')} description={t('Connect or enable a channel before composing.')}>
    {#snippet action()}{#if connect}<Button variant="primary" onclick={connect}>{t('Connect a channel')}</Button>{/if}{/snippet}
  </EmptyState>
{:else}
  <div class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,23rem),1fr))] items-start gap-5">
    <form class="card grid min-w-0 gap-4 wrap-anywhere" onsubmit={submit}>
      <h2 class="m-0">{original ? t('Edit proposal') : t('Compose and schedule')}</h2>
      {#if collection && item}
        <Alert tone="info">{t('Announcing ')}{collection} / {item}. {t('Delivery does not wait for the source item to be published.')}</Alert>
      {/if}
      <fieldset class="flex min-w-0 flex-wrap gap-3 rounded-md border-0 p-0">
        <legend>{t('Channels')}</legend>
        {#each active as c (c.id)}
          <label class="flex min-w-0 flex-wrap items-center gap-2 rounded-pill bg-page px-3.5 py-2 font-normal has-[:checked]:bg-selected has-[:checked]:text-link"><input type="checkbox" bind:group={ids} value={c.id} /> {c.name} <small>{c.kind}</small></label>
        {/each}
      </fieldset>
      <label class="grid min-w-0 gap-2">{t('Message')}<textarea class="w-full min-w-0" required rows="5" bind:value={message}></textarea></label>
      <label class="grid min-w-0 gap-2">{t('Link')}<input class="w-full" type="url" bind:value={link} placeholder="https://" /></label>
      {#if link && trackingBase}
        {#if ['localhost','127.0.0.1','[::1]'].includes(new URL(trackingBase).hostname)}
          <Alert tone="warn">Local test link only. Readers on other devices cannot open it. Configure a public tracking address before publishing externally.</Alert>
        {:else}<small>Clicks on this link will be counted separately for each destination.</small>{/if}
      {/if}
      <label class="grid min-w-0 gap-2">{t('Image or video URL')}<input class="w-full" type="url" bind:value={image} placeholder="https://" /></label>
      {#if image}<label class="grid min-w-0 gap-2">{t('Alternative text')}<input class="w-full" bind:value={alt} /></label>{/if}
      <label class="grid min-w-0 gap-2">{t('Schedule in local time')}<input class="w-full" type="datetime-local" step="1" bind:value={when} /></label>
      <small>{time ? formatTimestamp(time) + ' · ' + time : t('Send as soon as a publisher approves.')}</small>
      {#if error}<Alert tone="danger">{error}</Alert>{/if}
      <Button type="submit" variant="primary" {busy} disabled={!message.trim() || !targets.length || ids.length !== targets.length}>
        {original ? t('Save changes') : t('Ask for approval')}
      </Button>
    </form>
    <section class="card wrap-anywhere">
      <h2 class="m-0">{t('Preview')}</h2>
      {#each targets as c (c.id)}
        {@const length = Array.from(preview).length + (trackingBase && link ? trackingBase.length + "/omni/c/".length + 36 - Array.from(link).length : 0)}
        {@const max = limit(c, !!image)}
        <article class="my-4 rounded-md bg-page p-4">
          <strong>{c.name}</strong> <Badge tone={length > max ? 'warn' : 'neutral'}>{length} / {max}</Badge>
          <p class="whitespace-pre-wrap">{preview || t('Your message appears here.')}</p>
          {#if image}<small>{alt || t('Media')} · {image}</small>{/if}
        </article>
      {:else}<EmptyState title={t('Choose channels to preview')} />{/each}
      <small class="text-muted">{t('Counts are estimates. The server checks platform limits before saving.')}</small>
    </section>
  </div>
{/if}
