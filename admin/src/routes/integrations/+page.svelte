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
</script>

<svelte:head><title>Integrations · Contentera</title></svelte:head>

<div class="heading">
  <div>
    <div class="eyebrow">Omni publishing</div>
    <h1>{editing ? 'New HTTP integration' : 'Integrations'}</h1>
    <p class="muted">{editing ? 'Send approved posts to your own service.' : 'Manage custom HTTP channels for approved posts.'}</p>
  </div>
  {#if !loading && access?.custom_http && access.access.create_channels}
    <div class="actions">
      <input hidden type="file" accept=".json,application/json" bind:this={picker} onchange={(e) => loadTemplate(e.currentTarget)} />
      <button disabled={!!pending} onclick={() => picker?.click()}>Import template</button>
      {#if !editing}
        <button class="primary" disabled={!!pending} onclick={() => reset(true)}>+ New integration</button>
      {/if}
    </div>
  {/if}
</div>

{#if loading}
  <p role="status">Loading integrations…</p>
{:else if editing}
  {#if imported}
    <Alert>Template loaded locally. Review the mappings and enter a new name, approved endpoint, any fixed text and credentials before testing or saving.</Alert>
  {/if}
  <form onsubmit={submit} oninput={changed}>
    <fieldset disabled={!!pending}>
      <div class="columns">
        <div class="stack">
          <section>
            <h2><span>1</span> Destination</h2>
            <label>Channel name<input required maxlength="200" placeholder="Company website" bind:value={name} /></label>
            <label>Endpoint URL<span class="endpoint"><b>POST</b><input type="url" aria-label="Endpoint URL" required placeholder="https://publisher.example/posts" bind:value={endpoint} /></span></label>
            <p class="hint">Use a server-approved URL. The receiver must accept HEAD requests.</p>
            <div class="auth">
              <label>Authentication<select value={bearer ? 'bearer' : 'none'} onchange={(e) => { bearer = e.currentTarget.value === 'bearer'; token = ''; clearFeedback(); }}>
                <option value="bearer">Bearer token</option><option value="none">None</option>
              </select></label>
              {#if bearer}
                {#if access?.stored_secrets}
                  <label>Token from<select value={stored ? 'stored' : 'typed'} onchange={(e) => { stored = e.currentTarget.value === 'stored'; token = ''; }}>
                    <option value="typed">Type it here</option><option value="stored">Secret Manager</option>
                  </select></label>
                {/if}
                {#if stored}
                  <label>Secret name<input required placeholder="integrations/news" bind:value={token} /></label>
                {:else}
                  <label>Access token<input type="password" required autocomplete="new-password" placeholder="Stored encrypted" bind:value={token} /></label>
                {/if}
              {/if}
            </div>
          </section>
          <section>
            <h2><span>2</span> Request fields</h2>
            <p class="hint">Map each destination field to a value. Use dots for nested fields, such as article.title.</p>
            {#each rows as row, i (row)}
              <div class="mapping">
                <label>Destination field<input aria-label={'Destination field ' + (i+1)} required bind:value={row.key} placeholder="article.title" /></label>
                <label>Source<select aria-label={'Source ' + (i+1)} bind:value={row.source}>
                  {#each Object.entries(sources) as [key, label] (key)}<option value={key}>{label}</option>{/each}
                </select></label>
                <button type="button" class="remove" aria-label={'Remove field ' + (i+1)} disabled={rows.length===1} onclick={() => {rows.splice(i,1);changed();}}><Icon name="close" size={16} /></button>
              </div>
              {#if row.source === 'literal'}
                <label>Fixed text<input required={imported} bind:value={row.literal} /></label>
                <p class="hint">Channel readers can see this text. Keep secrets in the access token field.</p>
              {/if}
            {/each}
            <button type="button" class="link" onclick={() => {rows.push({key:'',source:'post.link',literal:''});changed();}}>+ Add field</button>
          </section>
          <section>
            <h2><span>3</span> Response fields</h2>
            <p class="hint">Where does the receiver return the published ID and link?</p>
            <div class="auth">
              <label>External ID path<input required bind:value={idPath} /></label>
              <label>URL path (optional)<input bind:value={urlPath} /></label>
            </div>
          </section>
        </div>
        <aside>
          <section>
            <h2>Request preview</h2>
            <p class="hint">Sample content · application/json</p>
            {#if preview.error}<Alert tone="danger">{preview.error}</Alert>
            {:else}<pre>{preview.json}</pre>{/if}
            <p class="hint">The connection test sends only a HEAD request. Saving fixes the destination and field mappings for this channel.</p>
            {#if error}<Alert tone="danger">{error}</Alert>{/if}
            {#if notice}<p class="success" role="status">{notice}</p>{/if}
            <div class="actions">
              <button value="test" disabled={!!preview.error}>{pending==='test' ? 'Testing…' : 'Test connection'}</button>
              <button value="save" class="primary" disabled={!!preview.error}>{pending==='save' ? 'Saving…' : 'Save channel'}</button>
              <button type="button" class="link" onclick={() => reset(false)}>Cancel</button>
            </div>
          </section>
        </aside>
      </div>
    </fieldset>
  </form>
{:else}
  {#if error}<Alert tone="danger">{error}</Alert>{/if}
  {#if notice}<p class="success" role="status">{notice}</p>{/if}
  {#if access && !access.custom_http}
    <Alert>Custom HTTP is disabled. Ask your administrator to set CONTENTERA_OMNI_CUSTOM_ENDPOINTS on the API and worker nodes.</Alert>
  {:else if access && !access.access.channels}
    <p class="muted">Channel read permission is required to view saved integrations.</p>
  {:else if !channels.length && !error}
    <p class="muted">No custom HTTP channels yet.</p>
  {/if}
  <div class="stack">
    {#each channels as channel (channel.id)}
      <section>
        <div class="heading">
          <div><h2>{channel.name}</h2><p class="muted">POST · {channel.config.endpoint}</p></div>
          <strong>{channel.status}</strong>
          <button disabled={!!pending} onclick={() => download(channel)}>Export template</button>
          {#if access?.access.update_channels && access.custom_http}
            <button disabled={!!pending} onclick={() => validate(channel)}>{pending === channel.id ? 'Testing…' : 'Test connection'}</button>
          {/if}
        </div>
        <p class="hint">Templates include field mappings and authentication method. Names, endpoints, fixed text values and credentials stay out of the file.</p>
        <details><summary>View mappings</summary><pre>{JSON.stringify({payload:channel.config.payload,response:channel.config.response},null,2)}</pre></details>
      </section>
    {/each}
  </div>
{/if}

<style>
  .heading, .actions { display:flex; align-items:center; justify-content:space-between; gap:1rem; flex-wrap:wrap }
  .heading { margin-bottom:1.3rem; overflow-wrap:anywhere }
  .heading h1,.heading h2,p { margin:0 }
  .eyebrow { color:var(--link); font-weight:600; font-size:var(--text-sm); margin-bottom:.3rem }
  fieldset { border:0; padding:0; margin:0; min-width:0 }
  .columns { display:grid; grid-template-columns:minmax(0,1.5fr) minmax(19rem,1fr); gap:var(--panel-gap); align-items:start }
  .stack { display:grid; gap:var(--panel-gap); min-width:0 }
  section { background:var(--surface); border-radius:var(--radius-card); box-shadow:var(--shadow); padding:var(--space-5); min-width:0 }
  h2 { display:flex; align-items:center; gap:.65rem }
  h2 span { background:var(--surface-2); display:grid; place-items:center; border-radius:50%; width:1.6rem;height:1.6rem; font-size:var(--text-sm) }
  label { display:grid; gap:.3rem; min-width:0; margin-top:.8rem }
  input,select { width:100%; color:var(--text); font-weight:400 }
  .auth,.mapping,.endpoint { display:grid; gap:.65rem; align-items:end; grid-template-columns:repeat(2,minmax(0,1fr)) }
  .mapping { grid-template-columns:minmax(0,1fr) minmax(0,1fr) auto }
  .endpoint { grid-template-columns:auto 1fr; align-items:center; gap:0 }
  .endpoint b { background:var(--surface-2); color:var(--text); display:grid; place-items:center; align-self:stretch; padding:0 .75rem; border:1px solid var(--border); border-right:0; border-radius:var(--radius-2) 0 0 var(--radius-2); font-size:var(--text-sm) }
  .endpoint input { border-radius:0 var(--radius-2) var(--radius-2) 0 }
  .remove { width:var(--hit-min); padding:0 }
  .link { margin-top:.85rem }
  aside { position:sticky; top:1rem; min-width:0 }
  pre { background:var(--surface-2); padding:1rem; border-radius:var(--radius-2); white-space:pre-wrap; overflow-wrap:anywhere; max-height:20rem; overflow:auto }
  .hint { font-size:var(--text-sm); color:var(--text-muted); margin-top:.45rem }
  .actions { margin-top:1rem; justify-content:start; gap:.6rem }
  .actions .link { margin:0 }
  .success { background:var(--ok-bg); color:var(--ok-fg); border-radius:var(--radius-2); padding:.75rem; margin:1rem 0 }
  summary { cursor:pointer; color:var(--link) }
  @media(max-width:1100px){ .columns { grid-template-columns:minmax(0,1fr) } aside {position:static} }
  @media(max-width:560px){ .auth {grid-template-columns:1fr} section {padding:.85rem} .mapping {grid-template-columns:minmax(0,1fr) auto} .mapping label:nth-child(2){grid-row:2} .remove{grid-row:1;grid-column:2} }
</style>
