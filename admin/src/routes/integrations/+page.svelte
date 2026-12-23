<script lang="ts">
  import Icon from '#lib/components/Icon.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { onMount } from 'svelte';
  import { api, ApiError, describeError, isMock } from '#lib/api/index.ts';
  import { exportTemplate, importTemplate, templateLimit } from '#lib/integration-templates.ts';
  import { credential, defaults, payload, responsePath, sources, type Channel, type Draft, type OmniAccess } from '#lib/integrations.ts';

  let access = $state<OmniAccess>();
  let channels = $state<Channel[]>([]);
  let picker = $state<HTMLInputElement>();
  let imported = $state(false);
  let dirty = $state(false);
  let loading = $state(true);
  let editing = $state(false);
  let pending = $state('');
  let error = $state('');
  let notice = $state('');
  let name = $state('');
  let endpoint = $state('');
  let bearer = $state(true);
  let token = $state('');
  let stored = $state(false);
  let rows = $state(defaults());
  let idPath = $state('data.id');
  let urlPath = $state('data.url');
  const preview = $derived.by(() => {
    try { return { json: JSON.stringify(payload(rows, true), null, 2) }; }
    catch (e) { return { error: (e as Error).message }; }
  });

  onMount(async () => {
    try {
      access = await api.omniAccess();
      if (access.access.channels) channels = await api.customChannels();
      editing = access.custom_http && access.access.create_channels && !channels.length;
    } catch (e) {
      error = e instanceof ApiError && e.code === 'omni_disabled'
        ? 'Omni is disabled. Ask your server administrator to enable publishing.'
        : describeError(e);
    } finally { loading = false; }
  });

  function clearFeedback() {
    error = '';
    notice = '';
  }

  function reset(open: boolean) {
    clearFeedback();
    name = endpoint = token = '';
    bearer = true;
    stored = false;
    rows = defaults();
    idPath = 'data.id';
    urlPath = 'data.url';
    editing = open;
    dirty = imported = false;
  }

  async function loadTemplate(input: HTMLInputElement) {
    const file = input.files?.[0];
    input.value = '';
    if (!file || pending) return;
    clearFeedback();
    pending = 'import';
    try {
      if (file.size > templateLimit) throw new Error('Templates must be 256 KiB or smaller.');
      const parsed = importTemplate(await file.text());
      if (editing && dirty && !confirm('Replace your unsaved integration with this template?')) return;
      reset(true);
      rows = parsed.rows;
      bearer = parsed.bearer;
      idPath = parsed.idPath;
      urlPath = parsed.urlPath;
      imported = dirty = true;
    } catch (e) { error = describeError(e); }
    finally { pending = ''; }
  }

  function download(channel: Channel) {
    clearFeedback();
    try {
      const json = exportTemplate(channel.config);
      const url = URL.createObjectURL(new Blob([json], { type: 'application/json' }));
      const link = document.createElement('a');
      link.href = url;
      link.download = 'contentera-http-v1.json';
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (e) { error = describeError(e); }
  }

  function changed() {
    dirty = true;
    clearFeedback();
  }

  function draft(): Draft {
    const url = new URL(endpoint.trim());
    if (url.username || url.password || url.search || url.hash || (url.protocol !== 'https:' && !(url.protocol === 'http:' && url.hostname === '127.0.0.1'))) {
      throw new Error('Use an approved HTTPS URL without credentials, query or fragment.');
    }
    if (!name.trim()) throw new Error('Enter a channel name.');
    if (bearer && !token.trim()) throw new Error(stored ? 'Enter the secret name.' : 'Enter the bearer token.');
    const response: Record<string,string> = { external_id: responsePath(idPath) };
    if (urlPath.trim()) response.url = responsePath(urlPath);
    return {
      kind: 'custom_http', name: name.trim(),
      config: { endpoint: url.href, method: 'POST',
        authentication: bearer ? {type:'bearer', credential:'access_token'} : {type:'none'},
        payload: payload(rows), response },
      credentials: bearer ? { access_token: credential(token, stored) } : {}
    };
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (pending) return;
    clearFeedback();
    const save = event.submitter?.getAttribute('value') === 'save';
    pending = save ? 'save' : 'test';
    try {
      const input = draft();
      if (save) {
        const channel = await api.createIntegration(input);
        if (access?.access.channels) channels = [channel, ...channels];
        reset(false);
        notice = channel.name + ' saved. The channel is available for Omni posts.';
      } else {
        await api.testIntegration(input);
        notice = isMock ? 'Simulated connection succeeded.' : 'Connection succeeded. No channel was saved and no post was sent.';
      }
    } catch (e) {
      error = e instanceof TypeError ? 'Enter a valid endpoint URL.' : describeError(e);
    } finally { pending = ''; }
  }

  async function validate(channel: Channel) {
    clearFeedback();
    pending = channel.id;
    try {
      const checked = await api.validateIntegration(channel.id);
      channels = channels.map((c) => c.id === checked.id ? checked : c);
      notice = (isMock ? 'Simulated check passed for ' : 'Connection verified for ') + checked.name + '.';
    } catch (e) { error = describeError(e); }
    finally { pending = ''; }
  }

  const headingClass = 'mb-[1.3rem] flex flex-wrap items-center justify-between gap-4 wrap-anywhere';
  const actionsClass = 'mt-4 flex flex-wrap items-center justify-start gap-[.6rem]';
  const sectionClass = 'min-w-0 rounded-lg bg-panel p-6 shadow-card max-[560px]:p-[.85rem]';
  const labelClass = 'grid size-[1.6rem] place-items-center rounded-full bg-page text-sm';
  const authClass = 'grid grid-cols-2 items-end gap-[.65rem] max-[560px]:grid-cols-[1fr]';
  const labelClass2 = 'mt-[.8rem] grid min-w-0 gap-[.3rem] max-[560px]:nth-2:row-2';
  const codeClass = 'max-h-80 overflow-auto rounded-md bg-page p-4 wrap-anywhere whitespace-pre-wrap';
</script>

<svelte:head><title>Integrations · Contentera</title></svelte:head>

<div class={['heading', headingClass]}>
  <div>
    <div class="mb-[.3rem] text-sm font-semibold text-link">Omni publishing</div>
    <h1 class="m-0">{editing ? 'New HTTP integration' : 'Integrations'}</h1>
    <p class="mx-0 mt-2 mb-0 text-muted">{editing ? 'Send approved posts to your own service.' : 'Manage custom HTTP channels for approved posts.'}</p>
  </div>
  {#if !loading && access?.custom_http && access.access.create_channels}
    <div class={['actions', actionsClass]}>
      <input class="w-full font-normal text-fg" hidden type="file" accept=".json,application/json" bind:this={picker} onchange={(e) => loadTemplate(e.currentTarget)} />
      <button disabled={!!pending} onclick={() => picker?.click()}>Import template</button>
      {#if !editing}
        <button class="primary" disabled={!!pending} onclick={() => reset(true)}>New integration</button>
      {/if}
    </div>
  {/if}
</div>

{#if loading}
  <p class="m-0" role="status">Loading integrations…</p>
{:else if editing}
  {#if imported}
    <Alert>Template loaded locally. Review the mappings and enter a new name, approved endpoint, any fixed text and credentials before testing or saving.</Alert>
  {/if}
  <form onsubmit={submit} oninput={changed}>
    <fieldset class="m-0 min-w-0 border-0 p-0" disabled={!!pending}>
      <div class="grid grid-cols-[minmax(0,1.5fr)_minmax(19rem,1fr)] items-start gap-5 max-[1100px]:grid-cols-1">
        <div class="grid min-w-0 gap-5">
          <section class={sectionClass}>
            <h2 class="flex items-center gap-[.65rem]"><span class={labelClass}>1</span> Destination</h2>
            <label class="mt-[.8rem] grid min-w-0 gap-[.3rem]">Channel name<input class="w-full" required maxlength="200" placeholder="Company website" bind:value={name} /></label>
            <label class="mt-[.8rem] grid min-w-0 gap-[.3rem]">Endpoint URL<span class="grid grid-cols-[auto_1fr] items-center gap-0"><b class="grid place-items-center self-stretch rounded-tl-md rounded-tr-none rounded-br-none rounded-bl-md border-y border-r-0 border-l border-y-line border-l-line bg-page px-3 text-sm text-fg">POST</b><input class="w-full" type="url" aria-label="Endpoint URL" required placeholder="https://publisher.example/posts" bind:value={endpoint} /></span></label>
            <p class="mx-0 mt-[.45rem] mb-0 text-sm text-muted">Use a server-approved URL. The receiver must accept HEAD requests.</p>
            <div class={authClass}>
              <label class="mt-[.8rem] grid min-w-0 gap-[.3rem]">Authentication<select class="w-full font-normal text-fg" value={bearer ? 'bearer' : 'none'} onchange={(e) => { bearer = e.currentTarget.value === 'bearer'; token = ''; clearFeedback(); }}>
                <option value="bearer">Bearer token</option><option value="none">None</option>
              </select></label>
              {#if bearer}
                {#if access?.stored_secrets}
                  <label class="mt-[.8rem] grid min-w-0 gap-[.3rem]">Token from<select class="w-full font-normal text-fg" value={stored ? 'stored' : 'typed'} onchange={(e) => { stored = e.currentTarget.value === 'stored'; token = ''; }}>
                    <option value="typed">Type it here</option><option value="stored">Secret Manager</option>
                  </select></label>
                {/if}
                {#if stored}
                  <label class="mt-[.8rem] grid min-w-0 gap-[.3rem]">Secret name<input class="w-full" required placeholder="integrations/news" bind:value={token} /></label>
                {:else}
                  <label class="mt-[.8rem] grid min-w-0 gap-[.3rem]">Access token<input class="w-full" type="password" required autocomplete="new-password" placeholder="Stored encrypted" bind:value={token} /></label>
                {/if}
              {/if}
            </div>
          </section>
          <section class={sectionClass}>
            <h2 class="flex items-center gap-[.65rem]"><span class={labelClass}>2</span> Request fields</h2>
            <p class="mx-0 mt-[.45rem] mb-0 text-sm text-muted">Map each destination field to a value. Use dots for nested fields, such as article.title.</p>
            {#each rows as row, i (row)}
              <div class="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto] items-end gap-[.65rem] max-[560px]:grid-cols-[minmax(0,1fr)_auto]">
                <label class={labelClass2}>Destination field<input class="w-full" aria-label={'Destination field ' + (i+1)} required bind:value={row.key} placeholder="article.title" /></label>
                <label class={labelClass2}>Source<select class="w-full font-normal text-fg" aria-label={'Source ' + (i+1)} bind:value={row.source}>
                  {#each Object.entries(sources) as [key, label] (key)}<option value={key}>{label}</option>{/each}
                </select></label>
                <button type="button" class="w-11 p-0 max-[560px]:col-2 max-[560px]:row-1" aria-label={'Remove field ' + (i+1)} disabled={rows.length===1} onclick={() => {rows.splice(i,1);changed();}}><Icon name="close" size={16} /></button>
              </div>
              {#if row.source === 'literal'}
                <label class="mt-[.8rem] grid min-w-0 gap-[.3rem]">Fixed text<input class="w-full" required={imported} bind:value={row.literal} /></label>
                <p class="mx-0 mt-[.45rem] mb-0 text-sm text-muted">Channel readers can see this text. Keep secrets in the access token field.</p>
              {/if}
            {/each}
            <button type="button" class="link mt-[.85rem]" onclick={() => {rows.push({key:'',source:'post.link',literal:''});changed();}}>+ Add field</button>
          </section>
          <section class={sectionClass}>
            <h2 class="flex items-center gap-[.65rem]"><span class={labelClass}>3</span> Response fields</h2>
            <p class="mx-0 mt-[.45rem] mb-0 text-sm text-muted">Where does the receiver return the published ID and link?</p>
            <div class={authClass}>
              <label class="mt-[.8rem] grid min-w-0 gap-[.3rem]">External ID path<input class="w-full" required bind:value={idPath} /></label>
              <label class="mt-[.8rem] grid min-w-0 gap-[.3rem]">URL path (optional)<input class="w-full" bind:value={urlPath} /></label>
            </div>
          </section>
        </div>
        <aside class="sticky top-4 min-w-0 max-[1100px]:static">
          <section class={sectionClass}>
            <h2 class="flex items-center gap-[.65rem]">Request preview</h2>
            <p class="mx-0 mt-[.45rem] mb-0 text-sm text-muted">Sample content · application/json</p>
            {#if preview.error}<Alert tone="danger">{preview.error}</Alert>
            {:else}<pre class={codeClass}>{preview.json}</pre>{/if}
            <p class="mx-0 mt-[.45rem] mb-0 text-sm text-muted">The connection test sends only a HEAD request. Saving fixes the destination and field mappings for this channel.</p>
            {#if error}<Alert tone="danger">{error}</Alert>{/if}
            {#if notice}<p class="mx-0 my-4 rounded-md bg-ok-bg p-3 text-ok-fg" role="status">{notice}</p>{/if}
            <div class={['actions', actionsClass]}>
              <button value="test" disabled={!!preview.error}>{pending==='test' ? 'Testing…' : 'Test connection'}</button>
              <button value="save" class="primary" disabled={!!preview.error}>{pending==='save' ? 'Saving…' : 'Save channel'}</button>
              <button type="button" class="link m-0" onclick={() => reset(false)}>Cancel</button>
            </div>
          </section>
        </aside>
      </div>
    </fieldset>
  </form>
{:else}
  {#if error}<Alert tone="danger">{error}</Alert>{/if}
  {#if notice}<p class="mx-0 my-4 rounded-md bg-ok-bg p-3 text-ok-fg" role="status">{notice}</p>{/if}
  {#if access && !access.custom_http}
    <Alert>Custom HTTP channels are turned off on this server. To turn them on, a server administrator adds the allowed addresses to <code>CONTENTERA_OMNI_CUSTOM_ENDPOINTS</code> on the API and worker nodes. Telegram, Facebook and the other channels do not need this: <a href="/omni">connect a channel</a>.</Alert>
  {:else if access && !access.access.channels}
    <p class="m-0 text-muted">Channel read permission is required to view saved integrations.</p>
  {:else if !channels.length && !error}
    <p class="m-0 text-muted">No custom HTTP channels yet.</p>
  {/if}
  <div class="grid min-w-0 gap-5">
    {#each channels as channel (channel.id)}
      <section class={sectionClass}>
        <div class={['heading', headingClass]}>
          <div><h2 class="m-0 flex items-center gap-[.65rem]">{channel.name}</h2><p class="m-0 text-muted">POST · {channel.config.endpoint}</p></div>
          <strong>{channel.status}</strong>
          <button disabled={!!pending} onclick={() => download(channel)}>Export template</button>
          {#if access?.access.update_channels && access.custom_http}
            <button disabled={!!pending} onclick={() => validate(channel)}>{pending === channel.id ? 'Testing…' : 'Test connection'}</button>
          {/if}
        </div>
        <p class="mx-0 mt-[.45rem] mb-0 text-sm text-muted">Templates include field mappings and authentication method. Names, endpoints, fixed text values and credentials stay out of the file.</p>
        <details><summary class="cursor-pointer text-link">View mappings</summary><pre class={codeClass}>{JSON.stringify({payload:channel.config.payload,response:channel.config.response},null,2)}</pre></details>
      </section>
    {/each}
  </div>
{/if}
