<script lang="ts">
  import Alert from '#lib/components/kit/Alert.svelte';
  import { beforeNavigate } from '$app/navigation';
  import { page } from '$app/state';
  import {
    ApiError,
    APPROVAL_LEVELS,
    PERMISSION_ACTIONS,
    PUBLIC_ROLE_ID,
    api,
    describeError,
    type ApprovalLevel,
    type Permission,
    type PermissionAction,
    type Role
  } from '#lib/api/index.ts';
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import PermissionEditor from '#lib/components/PermissionEditor.svelte';
  import { filterFields } from '#lib/filter/filter.ts';
  import {
    ACTION_LABEL,
    cellTags,
    diffPermissions,
    findPermission,
    matrixRows,
    normalizePermission,
    permKey,
    putPermission,
    setAllowed,
    setColumn,
    sortPermissions
  } from '#lib/permissions.ts';
  import { displayNameOf } from '#lib/collection-name.ts';
  import { live } from '#lib/stores/live.svelte.ts';

  const roleId = $derived(page.params.id ?? '');
  const isPublic = $derived(roleId === PUBLIC_ROLE_ID);

  let role = $state<Role | null>(null);
  let saved = $state<Permission[]>([]);
  let draft = $state<Permission[]>([]);
  let loading = $state(true);
  let loadError = $state<string | null>(null);
  let seq = 0;

  async function load(id: string) {
    const mine = ++seq;
    loading = true;
    loadError = null;
    role = null;
    selected = null;
    try {
      const [r, p] = await Promise.all([api.getRole(id), api.getPermissions(id)]);
      if (mine !== seq) return;
      role = r;
      saved = sortPermissions(p.map(normalizePermission));
      draft = structuredClone($state.snapshot(saved));
      validity = {};
      detail = { name: r.name, description: r.description ?? '', admin_access: r.admin_access, app_access: r.app_access, approve_change_sets: r.approve_change_sets ?? 'none' };
    } catch (e) {
      if (mine === seq) loadError = e instanceof ApiError && e.status === 404 ? 'This role does not exist.' : describeError(e);
    } finally {
      if (mine === seq) loading = false;
    }
  }

  $effect(() => {
    void load(roleId);
  });

  /* ---- role details ---- */
  let detail = $state<{ name: string; description: string; admin_access: boolean; app_access: boolean; approve_change_sets: ApprovalLevel }>({ name: '', description: '', admin_access: false, app_access: false, approve_change_sets: 'none' });
  const APPROVAL_HELP: Record<ApprovalLevel, string> = {
    none: 'None: cannot approve change sets',
    instant: 'Instant changes only (for example adding a field)',
    rewrite: 'Instant and rewrite changes',
    destructive: 'Everything a person may approve, including removals'
  };
  let detailBusy = $state(false);
  let detailError = $state<string | null>(null);
  let detailSaved = $state(false);
  const detailDirty = $derived(
    role !== null &&
      (detail.name !== role.name ||
        detail.description !== (role.description ?? '') ||
        detail.admin_access !== role.admin_access ||
        detail.app_access !== role.app_access ||
        detail.approve_change_sets !== (role.approve_change_sets ?? 'none'))
  );

  async function saveDetail(event: SubmitEvent) {
    event.preventDefault();
    if (!role) return;
    detailBusy = true;
    detailError = null;
    detailSaved = false;
    try {
      role = await api.updateRole(role.id, {
        name: detail.name.trim(),
        description: detail.description,
        admin_access: detail.admin_access,
        app_access: detail.app_access || detail.admin_access,
        ...(role.is_system ? {} : { approve_change_sets: detail.approve_change_sets })
      });
      detail.app_access = role.app_access;
      detailSaved = true;
    } catch (e) {
      detailError = e instanceof ApiError && e.code === 'role_exists' ? 'Another role already has this name.' : describeError(e);
    } finally {
      detailBusy = false;
    }
  }

  /* ---- matrix ---- */
  const collectionNames = $derived(live.schema?.collections.map((c) => c.name) ?? []);
  const publishing: { collection: string; action: PermissionAction; label: string }[] = [
    { collection: 'ochna_omni_channels', action: 'read', label: 'View channels' },
    { collection: 'ochna_omni_channels', action: 'create', label: 'Connect channels' },
    { collection: 'ochna_omni_channels', action: 'update', label: 'Manage channels' },
    { collection: 'ochna_omni_channels', action: 'delete', label: 'Delete channels' },
    { collection: 'ochna_omni_posts', action: 'read', label: 'View posts and deliveries' },
    { collection: 'ochna_omni_posts', action: 'create', label: 'Propose posts' },
    { collection: 'ochna_omni_posts', action: 'update', label: 'Edit and cancel posts' },
    { collection: 'ochna_omni_publish', action: 'update', label: 'May publish' }
  ];
  // Bulk collection grants must never implicitly grant publishing authority.
  const rows = $derived(matrixRows(collectionNames, draft).filter(row => !publishing.some(p => p.collection === row.name)));
  const workflowNames = $derived(new Set(live.schema?.collections
    .filter((c) => c.workflow === 'draft_publish').map((c) => c.name)));
  const actions = $derived(PERMISSION_ACTIONS.filter((a) => a !== 'publish' || workflowNames.size > 0));
  function editable(p: Permission) {
    return p.action !== 'publish' || workflowNames.has(p.collection);
  }

  // A live schema change can hide a Publish cell during an edit. Preserve its saved grant.
  const toSave = $derived([...draft.filter(editable), ...saved.filter((p) => !editable(p))]);
  const diff = $derived(diffPermissions(saved, toSave));
  const isAdminRole = $derived(role?.admin_access === true);

  let selected = $state<{ collection: string; action: PermissionAction } | null>(null);
  let validity = $state<Record<string, boolean>>({});
  const invalidCells = $derived(draft.filter(editable).map((p) => permKey(p.collection, p.action)).filter((key) => validity[key] === false));

  const selectedPerm = $derived(
    selected ? (findPermission(draft, selected.collection, selected.action) ?? null) : null
  );
  const selectedKey = $derived(selected ? permKey(selected.collection, selected.action) : '');
  const selectedCollection = $derived(selected ? live.schema?.collections.find((c) => c.name === selected!.collection) : undefined);
  const selectedFields = $derived(selectedCollection?.fields.map((f) => f.name) ?? []);

  function toggleCell(collection: string, action: PermissionAction, on: boolean) {
    draft = setAllowed(draft, collection, action, on);
    if (!on) {
      delete validity[permKey(collection, action)];
      if (selected?.collection === collection && selected.action === action) selected = null;
    } else {
      selected = { collection, action };
    }
  }

  function columnCollections(action: PermissionAction) {
    return action === 'publish' ? [...workflowNames] : rows.map((r) => r.name);
  }

  function toggleColumn(action: PermissionAction, on: boolean) {
    draft = setColumn(draft, columnCollections(action), action, on);
    if (!on && selected?.action === action) selected = null;
    if (!on) for (const r of rows) delete validity[permKey(r.name, action)];
  }

  function columnState(action: PermissionAction): boolean {
    const names = columnCollections(action);
    return names.length > 0 && names.every((name) => findPermission(draft, name, action));
  }

  function onEdited(p: Permission, ok: boolean) {
    const key = permKey(p.collection, p.action);
    const current = findPermission(draft, p.collection, p.action);
    // The editor reports once on mount; do not touch the draft unless something changed.
    if (!current || JSON.stringify(normalizePermission(current)) !== JSON.stringify(p)) {
      draft = putPermission(draft, p);
    }
    if (validity[key] !== ok) validity[key] = ok;
  }

  /* ---- saving ---- */
  let saving = $state(false);
  let saveError = $state<string | null>(null);
  let justSaved = $state(false);

  async function save() {
    if (invalidCells.length > 0) return;
    saving = true;
    saveError = null;
    justSaved = false;
    try {
      const result = await api.setPermissions(roleId, sortPermissions(toSave.map(normalizePermission)));
      saved = sortPermissions(result.map(normalizePermission));
      draft = structuredClone($state.snapshot(saved));
      validity = {};
      justSaved = true;
    } catch (e) {
      saveError =
        e instanceof ApiError && e.code === 'duplicate_permission'
          ? 'The list contains the same collection and action twice.'
          : describeError(e);
    } finally {
      saving = false;
    }
  }

  function discard() {
    draft = structuredClone($state.snapshot(saved));
    validity = {};
    selected = null;
    saveError = null;
  }

  beforeNavigate(({ cancel }) => {
    if (!diff.isEmpty && !confirm('You have unsaved permission changes. Leave this page and discard them?')) cancel();
  });

  const describe = (p: Permission) => `${ACTION_LABEL[p.action].toLowerCase()} on ${p.collection}`;
  const showValue = (v: string) => (v.length > 90 ? v.slice(0, 89) + '…' : v);

  let inspect = $state('');
  const inspected = $derived(collectionNames.includes(inspect) ? inspect : collectionNames[0]);
  const reviewGroups = $derived([
    { name: 'Added', entries: diff.added },
    { name: 'Removed', entries: diff.removed },
    { name: 'Updated', entries: diff.changed }
  ]);
  const allowClass = 'inline-flex items-center gap-2 text-md text-fg';
</script>

<svelte:head>
  <title>{role?.name ?? 'Role'} · Contentera admin</title>
</svelte:head>

<svelte:window
  onbeforeunload={(e) => {
    if (!diff.isEmpty) e.preventDefault();
  }}
/>

<AdminOnly>
  <nav class="mb-2 text-sm text-muted" aria-label="Breadcrumb">
    <a href="/roles">Roles</a> <span aria-hidden="true">/</span> <span aria-current="page">{role?.name ?? roleId}</span>
  </nav>

  {#if loadError}
    <Alert flush tone="danger">{loadError}</Alert>
  {:else if loading || !role}
    <p class="text-muted" role="status">Loading role…</p>
  {:else}
    <div class="page-title">
      <h1>{role.name}</h1>
      {#if role.is_system}<span class="tag">built in</span>{/if}
    </div>

    {#if isPublic}
      <p class="text-muted">
        The Public role applies to anonymous requests and to users without a role. Whatever you grant here is reachable
        without signing in, so grant it carefully.
      </p>
    {:else}
      <div class="mb-6 grid items-start gap-5 xl:grid-cols-[minmax(0,1.4fr)_minmax(300px,1fr)]">
      <form class="card grid gap-3" onsubmit={saveDetail} aria-label="Role details" novalidate>
        <div class="grid gap-1">
          <label for="d-name">Name</label>
          <input class="w-full" id="d-name" type="text" bind:value={detail.name} disabled={role.is_system} />
        </div>
        <div class="grid gap-1">
          <label for="d-desc">Description</label>
          <input class="w-full" id="d-desc" type="text" bind:value={detail.description} />
        </div>
        <label class="flex items-center gap-2 text-md text-fg"><input type="checkbox" bind:checked={detail.app_access} disabled={detail.admin_access || role.is_system} /> May use the admin app</label>
        <label class="flex items-center gap-2 text-md text-fg"><input type="checkbox" bind:checked={detail.admin_access} disabled={role.is_system} /> Administrator</label>
        <div class="grid gap-1">
          <label for="d-approve">May approve change sets</label>
          <select id="d-approve" bind:value={detail.approve_change_sets} disabled={role.is_system || detail.admin_access} data-testid="role-approve-level">
            {#each APPROVAL_LEVELS as level (level)}<option value={level}>{APPROVAL_HELP[level]}</option>{/each}
          </select>
          <p class="small text-muted">
            Reviewers decide the change sets that agents and people propose. Nobody approves their own, and permission changes always need an administrator.
          </p>
        </div>
        {#if detailError}<Alert flush tone="danger">{detailError}</Alert>{/if}
        {#if detailSaved && !detailDirty}<Alert flush tone="ok">Role saved.</Alert>{/if}
        <div class="actions">
          <button type="submit" class="primary" disabled={!detailDirty || detailBusy || !detail.name.trim()}>{detailBusy ? 'Saving…' : 'Save details'}</button>
        </div>
      </form>
      {#if inspected}
        <aside class="card grid gap-3" aria-label="Access preview">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h2 class="m-0 text-lg">Access preview</h2>
            <span class="tag">{diff.isEmpty?'Saved role':'Unsaved role'}</span>
          </div>
          <label class="grid gap-2">Check collection
            <select value={inspected} onchange={e=>inspect=e.currentTarget.value}>
              {#each collectionNames as name (name)}
                <option value={name}>{displayNameOf(name,live.schema?.collections)}</option>
              {/each}
            </select>
          </label>
          <dl class="m-0" aria-live="polite">
            {#each actions as action (action)}
              {@const grant = findPermission(draft, inspected, action)}
              {@const tags = grant ? cellTags(grant).filter(tag => tag !== 'all fields') : []}
              <div class="flex flex-wrap justify-between gap-2 border-t border-line-soft py-2">
                <dt>{ACTION_LABEL[action]}</dt>
                <dd class="m-0 text-right">
                  {#if action==='publish'&&!workflowNames.has(inspected)}No workflow
                  {:else if isAdminRole}Administrator
                  {:else if !grant}<span class="text-muted">Not granted</span>
                  {:else if tags.length}Limited · {tags.join(', ')}
                  {:else}<strong class="text-link">Granted</strong>{/if}
                </dd>
              </div>
            {/each}
          </dl>
          <small class="text-muted">Shows this role’s grants. Agent limits and record rules can further restrict access.</small>
        </aside>
      {/if}
      </div>
    {/if}

    {#if isAdminRole}
      <Alert flush tone="warn">
        Administrators are not restricted by permissions: they can read and write everything, including collections that
        have no permission rows. The matrix below has no effect for this role.
      </Alert>
    {/if}

    <h2 id="matrix-h">Permissions</h2>
    {#if !isPublic}
      <fieldset class="card">
        <legend>Omnichannel publishing</legend>
        {#each publishing as grant (permKey(grant.collection, grant.action))}
          <label class={allowClass}>
            <input type="checkbox" disabled={isAdminRole}
              checked={isAdminRole || !!findPermission(draft, grant.collection, grant.action)}
              onchange={e => draft = setAllowed(draft, grant.collection, grant.action, e.currentTarget.checked)} />
            {grant.label}
          </label>
        {/each}
      </fieldset>
    {/if}
    {#if live.schemaError && !live.schema}
      <Alert flush tone="danger">The schema could not be loaded: {live.schemaError}</Alert>
    {:else if !live.schema}
      <p class="text-muted" role="status">Loading schema…</p>
    {:else if rows.length === 0}
      <p class="card text-muted">There are no collections to set permissions for.</p>
    {:else}
      <div class="table-wrap">
        <table class="data" aria-labelledby="matrix-h" data-testid="permission-matrix">
          <thead>
            <tr>
              <th scope="col">Collection</th>
              {#each actions as action (action)}
                <th scope="col">
                  <label class="inline-flex items-center gap-2 text-sm font-semibold text-muted">
                    <input
                      type="checkbox"
                      checked={columnState(action)}
                      disabled={isAdminRole}
                      onchange={(e) => toggleColumn(action, e.currentTarget.checked)}
                      aria-label={action === 'publish' ? 'Allow publish on all workflow collections' : `Allow ${action} on all collections`}
                    />
                    {ACTION_LABEL[action]}
                  </label>
                </th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each rows as row (row.name)}
              <tr data-testid="matrix-row" data-collection={row.name}>
                <th class="text-md font-normal text-fg" scope="row">
                  <span class="block font-medium">{displayNameOf(row.name, live.schema?.collections)}</span>
                  <code class="text-muted">{row.name}</code>
                  {#if row.orphan}<span class="tag warn" title="Not in the schema any more">gone</span>{/if}
                </th>
                {#each actions as action (action)}
                  {@const perm = findPermission(draft, row.name, action)}
                  {@const key = permKey(row.name, action)}
                  {#if action === 'publish' && !workflowNames.has(row.name)}
                    <td class="min-w-34 align-top"><span aria-label="Not applicable">—</span></td>
                  {:else}
                    <td class="min-w-34 align-top [&.active]:bg-info-bg" class:active={selected !== null && selectedKey === key} data-cell={key}>
                      <label class={allowClass}>
                        <input
                          type="checkbox"
                          checked={perm !== undefined}
                          disabled={isAdminRole}
                          onchange={(e) => toggleCell(row.name, action, e.currentTarget.checked)}
                          aria-label="Allow {action} on {row.name}"
                        />
                        <span class="sr-only">{ACTION_LABEL[action]}</span>
                      </label>
                      {#if perm}
                        <div class="my-1 flex flex-wrap gap-1">
                          {#each cellTags(perm) as t (t)}<span class="tag" class:warn={t === 'row filter' || t === 'validation'}>{t}</span>{/each}
                        </div>
                        <button
                          type="button"
                          class="small"
                          aria-pressed={selected !== null && selectedKey === key}
                          disabled={isAdminRole}
                          onclick={() => (selected = selectedKey === key ? null : { collection: row.name, action })}
                          aria-label="Configure {action} on {row.name}"
                        >
                          {selected !== null && selectedKey === key ? 'Close' : 'Configure'}
                        </button>
                      {:else}
                        <span class="ml-1 text-sm text-muted">No access</span>
                      {/if}
                    </td>
                  {/if}
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      {#if selected && selectedPerm && editable(selectedPerm)}
        <div class="card editor-card mt-4">
          {#key selectedKey}
            <PermissionEditor
              value={selectedPerm}
              fieldNames={selectedFields}
              filterFieldDefs={filterFields(selectedCollection)}
              orphan={selectedCollection === undefined}
              onchange={onEdited}
              uid="pe"
            />
          {/key}
        </div>
      {/if}
    {/if}

    {#if !diff.isEmpty}
      <details class="card my-4" open data-testid="access-review">
        <summary class="cursor-pointer font-semibold">Review changes to {role.name}</summary>
        <p>{isPublic?'These changes affect visitors who are not signed in.':'Saving changes access for everyone using this role.'}</p>
        {#each reviewGroups as group (group.name)}
          {#each group.entries as item (permKey(item.collection,item.action))}
            <div class="flex flex-wrap gap-2 border-t border-line-soft py-2">
              <strong>{group.name}</strong>
              {publishing.find(g=>g.collection===item.collection&&g.action===item.action)?.label ?? ACTION_LABEL[item.action]}
              · {item.collection}
              {#if 'changes' in item}
                {#each item.changes as change (change.what)}
                  <span class="w-full text-sm wrap-anywhere">{change.what} · {change.from} → {change.to}</span>
                {/each}
              {/if}
            </div>
          {/each}
        {/each}
      </details>
    {/if}
    <div class="sticky bottom-0 z-4 mt-4 flex flex-wrap items-center justify-between gap-3 rounded-md border border-line bg-panel px-4 py-3 shadow-card" role="region" aria-label="Save permissions">
      <div class="summary" aria-live="polite" data-testid="diff-summary">
        {#if diff.isEmpty}
          <span class="text-muted">No unsaved changes.</span>
        {:else}
          <strong>Unsaved:</strong>
          {diff.added.length} added, {diff.changed.length} changed, {diff.removed.length} removed
        {/if}
      </div>
      <div class="actions">
        <button type="button" onclick={discard} disabled={diff.isEmpty || saving}>Discard changes</button>
        <button type="button" class="primary" onclick={save} disabled={diff.isEmpty || saving || invalidCells.length > 0} data-testid="save-permissions">
          {saving ? 'Saving…' : 'Save permissions'}
        </button>
      </div>
    </div>
    {#if invalidCells.length > 0}
      <Alert flush tone="danger">Fix the errors in {invalidCells.join(', ')} before saving.</Alert>
    {/if}
    {#if saveError}<Alert flush tone="danger">{saveError}</Alert>{/if}
    {#if justSaved && diff.isEmpty}<Alert flush tone="ok" testid="permissions-saved">Permissions saved. They apply immediately.</Alert>{/if}

    {#if !diff.isEmpty}
      <details class="mt-3 text-sm">
        <summary>Review changes</summary>
        <ul class="mx-0 mt-2 mb-0 grid gap-1 pl-4">
          {#each diff.added as p (permKey(p.collection, p.action))}<li><span class="tag ok">added</span> {describe(p)}</li>{/each}
          {#each diff.removed as p (permKey(p.collection, p.action))}<li><span class="tag danger">removed</span> {describe(p)}</li>{/each}
          {#each diff.changed as c (permKey(c.collection, c.action))}
            <li>
              <span class="tag warn">changed</span> {c.action} on {c.collection}
              <ul class="mx-0 mt-2 mb-0 grid gap-1 pl-4">
                {#each c.changes as ch (ch.what)}<li><strong>{ch.what}</strong>: <code>{showValue(ch.from)}</code> to <code>{showValue(ch.to)}</code></li>{/each}
              </ul>
            </li>
          {/each}
        </ul>
      </details>
    {/if}
  {/if}
</AdminOnly>
