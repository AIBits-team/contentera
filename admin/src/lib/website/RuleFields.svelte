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

<fieldset class="mx-0 my-3 border-0 p-0">
  <legend class="mb-1 p-0">Screen size</legend>
  {#each screens as screen (screen)}<label class="m-0 flex min-h-8 items-center gap-2">
      <input class="m-0 w-auto"
        type="checkbox"
        checked={on.includes(screen)}
        onchange={(e) => {
          patch({ on: e.currentTarget.checked ? [...on, screen] : on.filter((s) => s !== screen) });
          e.currentTarget.checked = on.includes(screen);
        }}
      />{labels[screen]}
    </label>{/each}
</fieldset>
{#each [['from', 'From'], ['until', 'Until']] as const as [key, label] (key)}<label class="mx-0 mt-3 mb-1 block">
    {label}<input class="mt-1.5 box-border block w-full"
      type="datetime-local"
      value={local(value?.[key])}
      onchange={(e) =>
        patch({ [key]: e.currentTarget.value ? new Date(e.currentTarget.value).toISOString() : undefined })}
    />
  </label>{/each}
<label class="mx-0 mt-3 mb-1 block">
  Campaign tag<input class="mt-1.5 box-border block w-full"
    maxlength="80"
    placeholder="winter-sale"
    value={value?.campaign ?? ''}
    onchange={(e) => patch({ campaign: e.currentTarget.value.trim() || undefined })}
  />
</label>
<small class="block wrap-anywhere">Matches a page link that ends with ?utm_campaign={value?.campaign ?? 'winter-sale'}</small>
<label class="mx-0 mt-3 mb-1 block">
  Visitor<select class="mt-1.5 box-border block w-full"
    disabled={!visits}
    value={visits ? (value?.visitor ?? '') : ''}
    onchange={(e) => patch({ visitor: (e.currentTarget.value || undefined) as Rules['visitor'] })}
  >
    <option value="">Everyone</option>
    <option value="first">First visit</option>
    <option value="returning">Returning visitors</option>
  </select>
</label>
<label class="m-0 flex min-h-8 items-center gap-2">
  <input class="m-0 w-auto" type="checkbox" checked={visits} onchange={(e) => allow(e.currentTarget.checked)} />
  Remember returning visitors
</label>
<small class="block wrap-anywhere">
  Applies to the whole website. It stores a small marker in the visitor’s browser, which may need consent in some
  countries.
</small>
{#if error}<p class="text-danger" role="alert">{error}</p>{/if}
