<script lang="ts">
  type Target = {
    name: string;
    provider: string;
    domain: string;
    revision: string;
    events: { id: string; state: string; at: string; release: string }[];
  };
  let {
    history,
    review = false,
    action,
    busy
  }: {
    history: { history: { id: string; at: string }[]; targets: Target[] } | null;
    review?: boolean;
    busy: boolean;
    action: (kind: string, release: string, options: object) => Promise<void>;
  } = $props();
  let provider = $state('static'),
    project = $state(''),
    domain = $state(''),
    release = $state(''),
    destination = $state(''),
    confirmation = $state('');
  const targets = $derived(history?.targets ?? []);
  const target = $derived(targets.find((t) => t.name === destination));
  const selected = $derived(review ? '' : release || history?.history[0]?.id || '');
  const approval = $derived(target?.revision + ':' + selected + ':' + target?.events[0]?.id);
  async function publish(verifyOnly = false) {
    if (!target) return;
    confirmation = '';
    await action('external', selected, {
      name: target.name,
      revision: target.revision,
      previous: target.events[0]?.id ?? null,
      verifyOnly
    });
  }
</script>

{#if review || selected}
  <details>
    <summary>{review ? 'Export reviewed website' : 'External hosting & export'}</summary>
    <p>
      {review
        ? 'Download these reviewed pages without changing the live site.'
        : 'Choose a release. Redeploy a previous release to roll back an external site.'}
    </p>
    <div>
      {#if !review}
        <label>
          Release<select bind:value={release}>
            <option value="">Latest</option>{#each history?.history ?? [] as r (r.id)}<option value={r.id}>
                {r.id.slice(0, 8)} · {new Date(r.at).toLocaleString()}
              </option>{/each}
          </select>
        </label>
        <label>
          Destination<select bind:value={destination}>
            <option value="">Download package</option>{#each targets as t (t.name)}<option value={t.name}>
                {t.name} · {t.domain}
              </option>{/each}
          </select>
        </label>
      {/if}
      {#if target}
        <strong>{target.provider} · {target.domain}</strong>
        {#if confirmation === approval}<button disabled={busy} onclick={() => publish()}>
            Confirm deploy {selected.slice(0, 8)} to {target.domain}
          </button><button onclick={() => (confirmation = '')}>Cancel</button>
        {:else}<button disabled={busy} onclick={() => (confirmation = approval)}>Deploy release</button>{/if}
        {#if target.events.some((e) => e.release === selected)}<button
            disabled={busy}
            onclick={() => publish(true)}
          >
            Verify HTTPS
          </button>{/if}
      {:else}
        <label>
          Package<select bind:value={provider}>
            <option value="static">Static ZIP</option><option value="workers">
              Cloudflare Workers
            </option><option value="pages">Cloudflare Pages</option><option value="docker">
              Docker / VPS
            </option>
          </select>
        </label>
        {#if ['workers', 'pages'].includes(provider)}<label>
            Project<input placeholder="cedar-trails" bind:value={project} />
          </label>{/if}
        {#if ['workers', 'docker'].includes(provider)}<label>
            Custom domain (optional)<input bind:value={domain} placeholder="example.com" />
          </label>{/if}
        <button disabled={busy} onclick={() => action('export', selected, { provider, project, domain })}>
          Download ZIP
        </button>
      {/if}
    </div>
    {#if target}
      {#each target.events as entry (entry.id)}<p>
          {entry.state} · {entry.release.slice(0, 8)} · {new Date(entry.at).toLocaleString()}
        </p>{/each}
    {:else if !review && !targets.length}<small>
        Direct deployment requires an operator-configured target for this website.
      </small>{/if}
  </details>
{/if}

<style>
  details {
    border: 1px solid var(--border);
    padding: 12px;
    border-radius: 10px;
  }
  summary {
    cursor: pointer;
    font-weight: 600;
  }
  div {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: end;
  }
  label {
    font-size: 13px;
  }
  select,
  input {
    display: block;
    width: auto;
    max-width: 100%;
  }
  p {
    font-size: 14px;
  }
</style>
