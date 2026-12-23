<script lang="ts">
  import type { Audience } from './animate';
  import { calm } from './behaviors';
  import { screens } from './catalog';
  import { local } from './time';
  let {
    value,
    change,
    replay,
    visits
  }: { value: Audience; change: (a: Audience) => void; replay: () => void; visits: boolean } = $props();
  const labels = { Phone: 'Phone', Tablet: 'Tablet', Desktop: 'Computer' };
</script>

<div class="flex flex-wrap items-end gap-x-4 gap-y-2 rounded-md border border-line bg-panel px-3 py-2" role="group" aria-label="View as">
  <label class="grid gap-1 text-sm">
    Screen<select class="m-0 box-border h-11"
      value={value.screen ?? 'Desktop'}
      onchange={(e) => change({ ...value, screen: e.currentTarget.value as Audience['screen'] })}
    >
      {#each screens as screen (screen)}<option value={screen}>{labels[screen]}</option>{/each}
    </select>
  </label>
  {#if visits}<label class="grid gap-1 text-sm">
      Visitor<select class="m-0 box-border h-11"
        value={value.visitor ?? 'first'}
        onchange={(e) => change({ ...value, visitor: e.currentTarget.value as Audience['visitor'] })}
      >
        <option value="first">First visit</option><option value="returning">Returning</option>
      </select>
    </label>{/if}
  <label class="grid gap-1 text-sm">
    Date<input class="m-0 box-border h-11"
      type="datetime-local"
      value={value.now === undefined ? '' : local(new Date(value.now).toISOString())}
      onchange={(e) =>
        change({ ...value, now: e.currentTarget.value ? new Date(e.currentTarget.value).getTime() : undefined })}
    />
  </label>
  <label class="grid gap-1 text-sm">
    Campaign tag<input class="m-0 box-border h-11"
      maxlength="80"
      placeholder="None"
      value={value.campaign ?? ''}
      onchange={(e) => change({ ...value, campaign: e.currentTarget.value })}
    />
  </label>
  <label class="flex min-h-11 items-center gap-2 text-sm">
    <input class="m-0 w-auto"
      type="checkbox"
      checked={value.calm ?? calm()}
      onchange={(e) => change({ ...value, calm: e.currentTarget.checked })}
    />Less motion
  </label>
  <button onclick={replay}>Play again</button>
</div>
