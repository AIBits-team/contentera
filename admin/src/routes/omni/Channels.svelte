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
  <form class="card mb-4 grid grid-cols-[repeat(auto-fit,minmax(min(100%,13rem),1fr))] gap-4" onsubmit={e => { e.preventDefault(); void save(replace); }}>
    <h2 class="col-span-full m-0">{replace ? t('Replace token for ') + replace.name : t('Connect a channel')}</h2>
    {#if !replace}
      <label class="grid min-w-0 gap-[.4rem]">{t('Platform')}
        <select class="w-full min-w-0" bind:value={kind} onchange={() => { target = token = ''; }}>
          {#each platforms as p (p.kind)}<option value={p.kind}>{p.name}</option>{/each}
        </select>
      </label>
      <label class="grid min-w-0 gap-[.4rem]">{t('Channel name')}<input class="w-full" required bind:value={name} /></label>
      {#if platform.key}
        <label class="grid min-w-0 gap-[.4rem]">{platform.field}
          {#if platform.choices}
            <select class="w-full min-w-0" required bind:value={target}>
              <option value="">{t('Choose privacy')}</option>
              {#each platform.choices as choice (choice)}<option>{choice}</option>{/each}
            </select>
          {:else}
            <input class="w-full" required bind:value={target} />
          {/if}
        </label>
      {/if}
    {/if}
    {#if storedSecrets}
      <label class="grid min-w-0 gap-[.4rem]">{t('Token from')}
        <select class="w-full min-w-0" value={stored ? 'stored' : 'typed'} onchange={e => { stored = e.currentTarget.value === 'stored'; token = ''; }}>
          <option value="typed">{t('Type it here')}</option>
          <option value="stored">{t('Secret Manager')}</option>
        </select>
      </label>
    {/if}
    {#if stored}
      <label class="grid min-w-0 gap-[.4rem]">{t('Secret name')}<input class="w-full" required placeholder="integrations/news" bind:value={token} /></label>
    {:else}
      <label class="grid min-w-0 gap-[.4rem]">{t('Access token')}<input class="w-full" required type="password" autocomplete="new-password" bind:value={token} /></label>
    {/if}
    <div class="actions col-span-full m-0 flex flex-wrap items-center gap-2 wrap-anywhere">
      <Button type="submit" variant="primary" {busy}>{replace ? t('Save token') : t('Connect channel')}</Button>
      {#if replace}<Button onclick={() => reset()}>{t('Cancel')}</Button>
      {:else}<Button href="/integrations">{t('Custom HTTP')}</Button>{/if}
    </div>
  </form>
{/if}
{#if access.channels}
  <section class="card">
    <h2 class="col-span-full m-0">{t('Connected channels')}</h2>
    {#each channels as c (c.id)}
      <div class="flex flex-wrap items-center justify-between gap-2 border-b border-line-soft py-4 wrap-anywhere">
        <div><strong>{c.name}</strong> · {c.kind} {c.account_label ?? ''}
          <Badge tone={c.status === 'active' ? 'ok' : c.status === 'credentials_invalid' ? 'danger' : 'warn'}>{c.status}</Badge>
          {#if c.last_error}<Alert tone="warn">{c.last_error}</Alert>{/if}
        </div>
        {#if access.update_channels}
          <div class="actions flex flex-wrap items-center gap-2 wrap-anywhere">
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
