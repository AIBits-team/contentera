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

<div class="tester" role="group" aria-label="View as">
  <label>
    Screen<select
      value={value.screen ?? 'Desktop'}
      onchange={(e) => change({ ...value, screen: e.currentTarget.value as Audience['screen'] })}
    >
      {#each screens as screen (screen)}<option value={screen}>{labels[screen]}</option>{/each}
    </select>
  </label>
  {#if visits}<label>
      Visitor<select
        value={value.visitor ?? 'first'}
        onchange={(e) => change({ ...value, visitor: e.currentTarget.value as Audience['visitor'] })}
      >
        <option value="first">First visit</option><option value="returning">Returning</option>
      </select>
    </label>{/if}
  <label>
    Date<input
      type="datetime-local"
      value={value.now === undefined ? '' : local(new Date(value.now).toISOString())}
      onchange={(e) =>
        change({ ...value, now: e.currentTarget.value ? new Date(e.currentTarget.value).getTime() : undefined })}
    />
  </label>
  <label>
    Campaign tag<input
      maxlength="80"
      placeholder="None"
      value={value.campaign ?? ''}
      onchange={(e) => change({ ...value, campaign: e.currentTarget.value })}
    />
  </label>
  <label class="check">
    <input
      type="checkbox"
      checked={value.calm ?? calm()}
      onchange={(e) => change({ ...value, calm: e.currentTarget.checked })}
    />Less motion
  </label>
  <button onclick={replay}>Play again</button>
</div>

<style>
  .tester {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 8px 16px;
    padding: 8px 12px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-2);
  }
  label {
    display: grid;
    gap: 4px;
    font-size: 13px;
  }
  select,
  input:not([type='checkbox']) {
    height: 44px;
    margin: 0;
    box-sizing: border-box;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
  }
  .check input {
    width: auto;
    margin: 0;
  }
</style>
