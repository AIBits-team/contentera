<script lang="ts">
  import { untrack } from 'svelte';
  import { Alert, Button, Badge, EmptyState } from '#lib/components/kit/index.ts';
  import { describeError } from '#lib/api/index.ts';
  import { isoToLocalInput, localInputToIso, formatTimestamp } from '#lib/datetime.ts';
  import { limit, omni, type Channel, type Post } from '#lib/omni.ts';
  import { t } from '#lib/overview.ts';
  let { trackingBase, channels, editing, submitted, source }: {
    trackingBase?:string|null; channels: Channel[]; editing?: Post; submitted: (post: Post) => void; source: Pick<URLSearchParams, 'get'>;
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
  <EmptyState title={t('No active channels')} description={t('Connect or enable a channel before composing.')} />
{:else}
  <div class="split">
    <form class="card" onsubmit={submit}>
      <h2>{original ? t('Edit proposal') : t('Compose and schedule')}</h2>
      {#if collection && item}
        <Alert tone="info">{t('Announcing ')}{collection} / {item}. {t('Delivery does not wait for the source item to be published.')}</Alert>
      {/if}
      <fieldset>
        <legend>{t('Channels')}</legend>
        {#each active as c (c.id)}
          <label class="choice"><input type="checkbox" bind:group={ids} value={c.id} /> {c.name} <small>{c.kind}</small></label>
        {/each}
      </fieldset>
      <label>{t('Message')}<textarea required rows="5" bind:value={message}></textarea></label>
      <label>{t('Link')}<input type="url" bind:value={link} placeholder="https://" /></label>
      {#if link && trackingBase}
        {#if ['localhost','127.0.0.1','[::1]'].includes(new URL(trackingBase).hostname)}
          <Alert tone="warn">Local test link only. Readers on other devices cannot open it. Configure a public tracking address before publishing externally.</Alert>
        {:else}<small>Clicks on this link will be counted separately for each destination.</small>{/if}
      {/if}
      <label>{t('Image or video URL')}<input type="url" bind:value={image} placeholder="https://" /></label>
      {#if image}<label>{t('Alternative text')}<input bind:value={alt} /></label>{/if}
      <label>{t('Schedule in local time')}<input type="datetime-local" step="1" bind:value={when} /></label>
      <small>{time ? formatTimestamp(time) + ' · ' + time : t('Send as soon as a publisher approves.')}</small>
      {#if error}<Alert tone="danger">{error}</Alert>{/if}
      <Button type="submit" variant="primary" {busy} disabled={!message.trim() || !targets.length || ids.length !== targets.length}>
        {original ? t('Save changes') : t('Ask for approval')}
      </Button>
    </form>
    <section class="card">
      <h2>{t('Preview')}</h2>
      {#each targets as c (c.id)}
        {@const length = Array.from(preview).length + (trackingBase && link ? trackingBase.length + "/omni/c/".length + 36 - Array.from(link).length : 0)}
        {@const max = limit(c, !!image)}
        <article>
          <strong>{c.name}</strong> <Badge tone={length > max ? 'warn' : 'neutral'}>{length} / {max}</Badge>
          <p>{preview || t('Your message appears here.')}</p>
          {#if image}<small>{alt || t('Media')} · {image}</small>{/if}
        </article>
      {:else}<EmptyState title={t('Choose channels to preview')} />{/each}
      <small class="muted">{t('Counts are estimates. The server checks platform limits before saving.')}</small>
    </section>
  </div>
{/if}

<style>
  .split { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,23rem),1fr)); gap:1rem; align-items:start; }
  form, label { display:grid; gap:.5rem; min-width:0; }
  form { gap:1rem; }
  h2 { margin:0; }
  input:not([type=checkbox]), textarea { width:100%; min-width:0; }
  fieldset { display:flex; gap:.75rem; flex-wrap:wrap; border:1px solid var(--border); border-radius:var(--radius-2); min-width:0; }
  .choice { display:flex; align-items:center; flex-wrap:wrap; }
  .card { overflow-wrap:anywhere; }
  article { margin:1rem 0; background:var(--surface-2); border-radius:var(--radius-2); padding:1rem; }
  p { white-space:pre-wrap; }
  .split .card {border-radius:20px;padding:clamp(16px,2vw,28px);border-color:var(--border-soft)}
  .choice {background:var(--surface-2);padding:8px 14px;border-radius:18px}
  .choice:has(:checked){background:var(--selected);color:var(--accent)}
  .split textarea{padding:16px;line-height:1.6;border-radius:14px}
  .split section {background:linear-gradient(145deg,var(--surface),var(--selected))}
.split form.card :is(input:not([type=checkbox]),textarea){background:var(--surface-2);border-color:var(--border-soft)}
.split form.card fieldset{border:none;padding:0}
.split form.card label{font-weight:550}
.split form.card .choice{font-weight:400}
</style>
