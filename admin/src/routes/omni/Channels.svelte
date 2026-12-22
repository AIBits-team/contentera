<script lang="ts">
  import { Alert, Badge, Button, EmptyState } from '#lib/components/kit/index.ts';
  import { describeError } from '#lib/api/index.ts';
  import { omni, platforms, type Channel, type Access } from '#lib/omni.ts';
  import { credential } from '#lib/integrations.ts';
  import { t } from '#lib/overview.ts';
  let { channels, access, storedSecrets, refresh }: { channels: Channel[]; access: Access; storedSecrets: boolean; refresh: () => Promise<void> } = $props();
  let kind = $state('telegram');
  let name = $state('');
  let target = $state('');
  let token = $state('');
  let stored = $state(false);
  let replace = $state<Channel>();
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  const platform = $derived(platforms.find(p => p.kind === kind)!);

  function reset(channel?: Channel) {
    replace = channel;
    kind = channel?.kind ?? 'telegram';
    stored = false;
    token = name = target = error = notice = '';
  }
  async function save(channel?: Channel, action = 'connect') {
    if (busy) return;
    busy = true;
    error = notice = '';
    try {
      const path = 'channels/' + channel?.id;
      if (action === 'validate') await omni(path + '/validate', 'POST');
      else if (action === 'toggle') await omni(path, 'PATCH', { status: channel?.status === 'active' ? 'disabled' : 'active' });
      else {
        const credentials = { [platform.token ?? 'access_token']: credential(token, stored) };
        token = '';
        if (channel) await omni(path, 'PATCH', { credentials });
        else {
          const config = platform.key ? { [platform.key]: target.trim() } : {};
          await omni('channels', 'POST', { kind, name: name.trim(), config, credentials });
        }
        reset();
      }
      notice = action === 'validate' ? t('Credentials validated.') : t('Channel saved.');
      await refresh();
    } catch (e) { error = describeError(e); }
    finally { busy = false; }
  }
</script>

{#if error}<Alert tone="danger">{error}</Alert>{/if}
{#if notice}<Alert tone="ok">{notice}</Alert>{/if}
{#if access.create_channels || replace}
  <form class="card" onsubmit={e => { e.preventDefault(); void save(replace); }}>
    <h2>{replace ? t('Replace token for ') + replace.name : t('Connect a channel')}</h2>
    {#if !replace}
      <label>{t('Platform')}
        <select bind:value={kind} onchange={() => { target = token = ''; }}>
          {#each platforms as p (p.kind)}<option value={p.kind}>{p.name}</option>{/each}
        </select>
      </label>
      <label>{t('Channel name')}<input required bind:value={name} /></label>
      {#if platform.key}
        <label>{platform.field}
          {#if platform.choices}
            <select required bind:value={target}>
              <option value="">{t('Choose privacy')}</option>
              {#each platform.choices as choice (choice)}<option>{choice}</option>{/each}
            </select>
          {:else}
            <input required bind:value={target} />
          {/if}
        </label>
      {/if}
    {/if}
    {#if storedSecrets}
      <label>{t('Token from')}
        <select value={stored ? 'stored' : 'typed'} onchange={e => { stored = e.currentTarget.value === 'stored'; token = ''; }}>
          <option value="typed">{t('Type it here')}</option>
          <option value="stored">{t('Secret Manager')}</option>
        </select>
      </label>
    {/if}
    {#if stored}
      <label>{t('Secret name')}<input required placeholder="integrations/news" bind:value={token} /></label>
    {:else}
      <label>{t('Access token')}<input required type="password" autocomplete="new-password" bind:value={token} /></label>
    {/if}
    <div class="actions">
      <Button type="submit" variant="primary" {busy}>{replace ? t('Save token') : t('Connect channel')}</Button>
      {#if replace}<Button onclick={() => reset()}>{t('Cancel')}</Button>
      {:else}<Button href="/integrations">{t('Custom HTTP')}</Button>{/if}
    </div>
  </form>
{/if}
{#if access.channels}
  <section class="card">
    <h2>{t('Connected channels')}</h2>
    {#each channels as c (c.id)}
      <div class="row">
        <div><strong>{c.name}</strong> · {c.kind} {c.account_label ?? ''}
          <Badge tone={c.status === 'active' ? 'ok' : c.status === 'credentials_invalid' ? 'danger' : 'warn'}>{c.status}</Badge>
          {#if c.last_error}<Alert tone="warn">{c.last_error}</Alert>{/if}
        </div>
        {#if access.update_channels}
          <div class="actions">
            <Button size="sm" disabled={busy} onclick={() => save(c,'validate')}>{t('Validate')}</Button>
            {#if platforms.some(p => p.kind === c.kind)}
              <Button size="sm" disabled={busy} onclick={() => reset(c)}>{t('Replace token')}</Button>
            {/if}
            {#if c.status !== 'credentials_invalid'}
              <Button size="sm" disabled={busy} onclick={() => save(c,'toggle')}>{c.status === 'active' ? t('Disable') : t('Enable')}</Button>
            {/if}
          </div>
        {/if}
      </div>
    {:else}<EmptyState title={t('No channels connected')} />{/each}
  </section>
{/if}

<style>
  form { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,13rem),1fr)); gap:1rem; margin-bottom:1rem; }
  h2, form .actions { grid-column:1/-1; margin:0; }
  label { display:grid; gap:.4rem; min-width:0; }
  input, select { width:100%; min-width:0; }
  .row, .actions { display:flex; align-items:center; gap:.5rem; flex-wrap:wrap; overflow-wrap:anywhere; }
  .row { justify-content:space-between; padding:1rem 0; border-bottom:1px solid var(--border-soft); }
</style>
