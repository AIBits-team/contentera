<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { Alert, Badge, Button, EmptyState } from '#lib/components/kit/index.ts';
  import ConfirmDialog from '#lib/components/ConfirmDialog.svelte';
  import { describeError } from '#lib/api/index.ts';
  import { formatTimestamp, isoToLocalInput, localInputToIso } from '#lib/datetime.ts';
  import { omni, safeLink, uncertain, type Access, type Attempt, type Channel, type Detail, type Post } from '#lib/omni.ts';
  import { t } from '#lib/overview.ts';

  let { access, channels, scheduleView, approvals, initial, edit }: {
    access: Access; channels: Channel[]; scheduleView:boolean; approvals: boolean; initial: string; edit: (post: Post) => void;
  } = $props();
  let filter = $state(untrack(() => approvals ? 'pending_approval' : scheduleView?'approved':''));
  let offset = $state(0);
  let posts = $state<Post[]>([]);
  let detail = $state<Detail>();
  let attempts = $state<Record<string,Attempt[]>>({});
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  let note = $state('');
  let when = $state('');
  let pending = $state<{ label: string; path: string; body: unknown; warning: string }>();
  const size = 20;
  const channel = (id: string) => channels.find(c => c.id === id);
  const label = (id: string) => channel(id)?.name ?? id;

  async function run(task: () => Promise<void>) {
    if (busy) return;
    error = notice = '';
    busy = true;
    try { await task(); } catch (e) { error = describeError(e); }
    finally { busy = false; }
  }
  async function list() {
    posts = await omni<Post[]>('posts', 'GET', undefined, {
      limit: String(size+1), offset: String(offset), ...(filter ? { status: filter } : {})
    });
  }
  async function select(id: string) {
    const next = await omni<Detail>('posts/' + id);
    detail = next;
    note = '';
    when = next.publish_at ? isoToLocalInput(next.publish_at) : '';
    attempts = {};
  }
  function browse(start: number) {
    detail = undefined;
    posts = [];
    offset = start;
    void run(list);
  }
  onMount(() => { void run(async () => { await list(); if (initial) await select(initial); }); });

  function confirm(label: string, path: string, warning: string, body: unknown = {}) {
    pending = { label, path, warning, body };
  }
  function schedule() {
    const time = when ? localInputToIso(when) : null;
    if (when && (!time || Date.parse(time) <= Date.now())) {
      error = t('Choose a future time or clear the schedule to send now.');
      return;
    }
    confirm(t('Reschedule'), 'posts/' + detail!.id + '/schedule',
      time ? t('Deliver at ') + formatTimestamp(time) : t('Send queued deliveries immediately.'), { publish_at: time });
  }
  async function apply() {
    const action = pending;
    const id = detail?.id;
    if (!action || !id) return;
    pending = undefined;
    await run(async () => {
      await omni(action.path, 'POST', action.body);
      detail = undefined;
      notice = t('Action completed.');
      await select(id);
      await list();
    });
  }
  async function history(id: string) {
    await run(async () => {
      attempts[id] = (await omni<{ attempts: Attempt[] }>('deliveries/' + id)).attempts;
    });
  }
</script>

{#if error}<Alert tone="danger">{error}</Alert>{/if}
{#if notice}<Alert tone="ok">{notice}</Alert>{/if}
<div class="split">
  <section class="card">
    <h2>{scheduleView?'Approved posts':approvals ? t('Awaiting approval') : t('Posts')}</h2>
    <div class="actions">
      {#if !approvals && !scheduleView}
        <select aria-label={t('Post status')} disabled={busy} value={filter} onchange={e => { filter = e.currentTarget.value; browse(0); }}>
          <option value="">{t('All statuses')}</option>
          {#each ['pending_approval','approved','rejected','cancelled'] as status (status)}
            <option value={status}>{status.replace('_',' ')}</option>
          {/each}
        </select>
      {/if}
      <Button size="sm" {busy} onclick={() => browse(0)}>{t('Refresh list')}</Button>
    </div>
    {#each posts.slice(0,size) as post (post.id)}
      <button class="post" disabled={busy} aria-pressed={post.id === detail?.id} onclick={() => run(() => select(post.id))}>
        <span>{post.body.slice(0,100)}</span>
        <small>{post.status.replace('_',' ')} · {scheduleView ? (post.publish_at?formatTimestamp(post.publish_at):'Immediate delivery') :formatTimestamp(post.created_at)}</small>
      </button>
    {:else}
      {#if !busy}<EmptyState title={t('No matching posts')} />{/if}
    {/each}
    <div class="actions">
      {#if offset}<Button disabled={busy} onclick={() => browse(offset-size)}>{t('Previous')}</Button>{/if}
      {#if posts.length > size}<Button disabled={busy} onclick={() => browse(offset+size)}>{t('Next')}</Button>{/if}
    </div>
  </section>

  {#if detail}
    {@const post = detail}
    {@const path = 'posts/' + post.id + '/'}
    <section class="card" data-testid="post-detail">
      <header><h2>{t('Post details')}</h2><Badge tone="info">{post.status.replace('_',' ')}</Badge></header>
      <p class="message">{post.body}</p>
      {#if post.link}<p>{post.link}</p>{/if}
      {#each post.media as media,i (i)}<p>{media.alt ?? t('Media')} · {media.url}</p>{/each}
      <p>{post.channel_ids.map(label).join(', ')}</p>
      {#if post.source_collection}<p>{t('Source')} · {post.source_collection} / {post.source_item}</p>{/if}
      <p>{post.publish_at ? formatTimestamp(post.publish_at) : post.status === 'pending_approval' ? t('As soon as approved') : t('No scheduled delay')}</p>
      {#if post.decision_note}<p>{t('Decision note')} · {post.decision_note}</p>{/if}
      {#if post.status === 'pending_approval'}
        {#if access.channels && post.media.length <= 1 && post.channel_ids.every(id => channel(id)?.status === 'active')}
          <Button disabled={busy} onclick={() => edit(post)}>{t('Edit proposal')}</Button>
        {/if}
        {#if access.publish}
          <label>{t('Review note')}<textarea bind:value={note}></textarea></label>
          <div class="actions">
            <Button variant="primary" disabled={busy} onclick={() => confirm(t('Approve'),path+'approve',
              post.publish_at && Date.parse(post.publish_at) > Date.now() ? t('Queue delivery for ') + formatTimestamp(post.publish_at) : t('Publish to the selected channels now.'), {note})}>{t('Approve')}</Button>
            <Button disabled={busy} onclick={() => confirm(t('Reject'),path+'reject',t('Reject this proposal without publishing.'), {note})}>{t('Reject')}</Button>
          </div>
        {/if}
      {/if}
      {#if post.status === 'approved' && access.publish && post.deliveries.every(d => d.state === 'queued')}
        <label>{t('Delivery time')}<input type="datetime-local" step="1" bind:value={when} /></label>
        <Button disabled={busy} onclick={schedule}>{t('Reschedule')}</Button>
      {/if}
      {#if post.status === 'pending_approval' || (post.status === 'approved' && post.deliveries.some(d => d.state === 'queued'))}
        <Button disabled={busy} onclick={() => confirm(t('Cancel post'),path+'cancel',t('Stop all remaining queued deliveries. Sent posts stay published.'))}>{t('Cancel post')}</Button>
      {/if}
      {#if post.deliveries.length}
        <header><h3>{t('Delivery results')}</h3><Button size="sm" {busy} onclick={() => run(() => select(post.id))}>{t('Refresh results')}</Button></header>
      {/if}
      {#each post.deliveries as d (d.id)}
        {@const endpoint = 'deliveries/' + d.id + '/'}
        {@const href = safeLink(d.external_url)}
        <article data-testid="delivery">
          <header><strong>{label(d.channel_id)}</strong>
            <Badge tone={d.state === 'failed' ? 'danger' : d.state === 'sent' ? 'ok' : 'neutral'}>{d.unpublished_at ? t('unpublished') : d.state}</Badge>
          </header>
          {#if d.last_error}<Alert tone="warn">{d.last_error_class} · {d.last_error}</Alert>{/if}
          {#if href && !d.unpublished_at}<a href={href} target="_blank" rel="noopener noreferrer">{t('View on platform')}</a>{/if}
          {#if d.state === 'queued' && d.next_attempt_at}<p>{t('Next attempt')} · {formatTimestamp(d.next_attempt_at)}</p>{/if}
          <div class="actions">
            <Button size="sm" disabled={busy} onclick={() => history(d.id)}>{t('Attempts')} ({d.attempt})</Button>
            {#if d.state === 'queued'}
              <Button size="sm" disabled={busy} onclick={() => confirm(t('Cancel delivery'),endpoint+'cancel',t('Stop delivery to ') + label(d.channel_id))}>{t('Cancel delivery')}</Button>
            {:else if access.publish && d.state === 'failed' && post.status === 'approved'}
              <Button size="sm" disabled={busy} onclick={() => confirm(uncertain(d) ? t('Retry despite duplicate risk') : t('Retry'),endpoint+'retry',
                uncertain(d) ? t('The platform may already have published this post. Check the platform first. Retrying could create a duplicate.') : t('Queue another delivery attempt.'), { allow_duplicate: !!uncertain(d) })}>{t('Retry')}</Button>
            {:else if access.publish && d.state === 'sent' && !d.unpublished_at && channel(d.channel_id)?.adapter?.can_delete}
              <Button size="sm" disabled={busy} onclick={() => confirm(t('Unpublish'),endpoint+'unpublish',t('Remove the published post from ') + label(d.channel_id))}>{t('Unpublish')}</Button>
            {/if}
          </div>
          {#if attempts[d.id]}
            {#each attempts[d.id] as a (a.attempt)}
              <p>#{a.attempt} · {a.outcome} · {formatTimestamp(a.started_at)} · {a.node} {a.http_status ?? ''} {a.message ?? ''}</p>
            {:else}<p>{t('No attempts yet.')}</p>{/each}
          {/if}
        </article>
      {/each}
    </section>
  {/if}
</div>
<ConfirmDialog open={!!pending} title={pending?.label ?? ''} confirmLabel={pending?.label} danger {busy} onconfirm={apply} oncancel={() => pending = undefined}>
  <p>{pending?.warning}</p>
</ConfirmDialog>

<style>
  .split { display:grid; gap:var(--panel-gap); grid-template-columns:repeat(auto-fit,minmax(min(100%,23rem),1fr)); align-items:start; }
  h2 { margin:0; }
  .card { overflow-wrap:anywhere; }
  header, .actions { display:flex; align-items:center; flex-wrap:wrap; gap:.5rem; margin:.75rem 0; }
  header { justify-content:space-between; }
  select { width:auto; }
  label, textarea, input { display:block; margin:.75rem 0; width:100%; }
  .post { display:grid; text-align:left; width:100%; gap:.3rem; margin:.5rem 0; padding:var(--space-3) var(--space-4); border-radius:var(--radius-2); font-size:var(--text-md); font-weight:400; white-space:normal; overflow-wrap:anywhere; }
  .post[aria-pressed=true] { background:var(--selected); border-color:transparent; }
  .message { white-space:pre-wrap; }
  article { border-top:1px solid var(--border-soft); }
</style>
