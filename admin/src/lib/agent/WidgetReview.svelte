<script lang="ts">
  let { value = $bindable(), readonly = false }: { value: string; readonly?: boolean } = $props();
  import {structural,insert as add} from '../website/living';
  const data = $derived(structural.includes(value) ? null : JSON.parse(value.replace(/^Add text below\n/, '')));
  function edit(field: string, next: string | number) {
    value = (value.startsWith(add) ? add : '') + JSON.stringify({ ...data, [field]: next }, null, 2);
  }
</script>

{#if data}
  {#if value.startsWith(add)}<strong>New text below</strong>{/if}
  {#if readonly}
    <p>{data.heading}</p>
    <p>{data.text}</p>
    <small>{data.color} · {data.motions?.[0]?.effect ?? 'No motion'}</small>
  {:else}
    {#if data.device}
      <label>{data.device} width · {data.width ?? 'Default'}{data.width ? '%' : ''}
        <input type="range" min="10" max="100" value={data.width??100} oninput={e=>edit('width',e.currentTarget.valueAsNumber)}/>
      </label>
    {/if}
    <label>Heading<input value={data.heading} oninput={(e) => edit('heading', e.currentTarget.value)} /></label>
    <label>
      Copy<textarea rows="3" value={data.text} oninput={(e) => edit('text', e.currentTarget.value)}></textarea>
    </label>
    <label>
      Color <input type="color" value={data.color} oninput={(e) => edit('color', e.currentTarget.value)} />
    </label>
    <small>{data.motions?.[0]?.effect ?? 'No motion'}</small>
  {/if}
{:else}<p>{value}</p>{/if}

<style>
  label {
    display: block;
    margin: 6px 0;
  }
  input:not([type='color']),
  textarea {
    display: block;
    width: 100%;
    padding: 8px;
  }
  p {
    white-space: pre-wrap;
    max-height: 100px;
    overflow: auto;
  }
</style>
