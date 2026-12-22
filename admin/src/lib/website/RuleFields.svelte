<script lang="ts">
  import { screens } from './catalog';
  import { parseRules, type Rules } from './motion';
  import { local } from './time';
  let {
    value,
    save,
    visits,
    allow
  }: {
    value?: Rules;
    save: (r: Rules | undefined) => void;
    visits: boolean;
    allow: (on: boolean) => void;
  } = $props();
  let error = $state('');
  const labels = { Phone: 'Phones', Tablet: 'Tablets', Desktop: 'Computers' };
  const on = $derived(value?.on ?? [...screens]);
  function patch(change: Partial<Rules>) {
    try {
      save(parseRules({ ...value, ...change }));
      error = '';
    } catch (e) {
      error = e instanceof Error ? e.message : 'Check this condition.';
    }
  }
</script>

<fieldset>
  <legend>Screen size</legend>
  {#each screens as screen (screen)}<label class="check">
      <input
        type="checkbox"
        checked={on.includes(screen)}
        onchange={(e) => {
          patch({ on: e.currentTarget.checked ? [...on, screen] : on.filter((s) => s !== screen) });
          e.currentTarget.checked = on.includes(screen);
        }}
      />{labels[screen]}
    </label>{/each}
</fieldset>
{#each [['from', 'From'], ['until', 'Until']] as const as [key, label] (key)}<label>
    {label}<input
      type="datetime-local"
      value={local(value?.[key])}
      onchange={(e) =>
        patch({ [key]: e.currentTarget.value ? new Date(e.currentTarget.value).toISOString() : undefined })}
    />
  </label>{/each}
<label>
  Campaign tag<input
    maxlength="80"
    placeholder="winter-sale"
    value={value?.campaign ?? ''}
    onchange={(e) => patch({ campaign: e.currentTarget.value.trim() || undefined })}
  />
</label>
<small>Matches a page link that ends with ?utm_campaign={value?.campaign ?? 'winter-sale'}</small>
<label>
  Visitor<select
    disabled={!visits}
    value={visits ? (value?.visitor ?? '') : ''}
    onchange={(e) => patch({ visitor: (e.currentTarget.value || undefined) as Rules['visitor'] })}
  >
    <option value="">Everyone</option>
    <option value="first">First visit</option>
    <option value="returning">Returning visitors</option>
  </select>
</label>
<label class="check">
  <input type="checkbox" checked={visits} onchange={(e) => allow(e.currentTarget.checked)} />
  Remember returning visitors
</label>
<small>
  Applies to the whole website. It stores a small marker in the visitor’s browser, which may need consent in some
  countries.
</small>
{#if error}<p role="alert">{error}</p>{/if}

<style>
  fieldset {
    border: 0;
    padding: 0;
    margin: 12px 0;
  }
  legend {
    padding: 0;
    margin-bottom: 4px;
  }
  label {
    display: block;
    margin: 12px 0 4px;
  }
  input:not([type='checkbox']),
  select {
    display: block;
    width: 100%;
    box-sizing: border-box;
    margin-top: 6px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    min-height: 32px;
  }
  .check input {
    width: auto;
    margin: 0;
  }
  small {
    display: block;
    overflow-wrap: anywhere;
  }
  p {
    color: var(--danger);
  }
</style>
