<script lang="ts">
  import { defaultOnDelete, type RelationRow } from '#lib/collection-relations.ts';
  let { row = $bindable(), targets, source, disabled = false, saved = false, friendly = false }: {
    row: RelationRow; targets: readonly string[]; source: string; disabled?: boolean; saved?: boolean; friendly?: boolean;
  } = $props();
  const title = (s:string) => s.charAt(0).toUpperCase()+s.slice(1).replaceAll('_',' ');
  const group = $props.id();
  const multiple = $derived(row.kind === 'many_to_many');

  function changeKind(kind:RelationRow['kind']) {
    row.kind = kind;
    row.on_delete = defaultOnDelete(kind);
    if (kind==='many_to_many') row.required=false;
  }
</script>

<div class="choices">
  <p>Reuse entries your team already created.</p>
  <label>Where should choices come from?
    <select value={row.target} disabled={disabled || saved} onchange={e=>{
      const next=e.currentTarget.value;
      if(!row.name || row.name===row.target || row.name===title(row.target)) row.name=friendly?title(next):next;
      row.target=next;
    }}>
      <option disabled value="">Choose a collection</option>
      {#each targets as target (target)}<option value={target}>{title(target)}</option>{/each}
    </select>
  </label>
  <fieldset disabled={disabled || saved}>
    <legend>How many can an editor choose?</legend>
    <div class="options">
      <label><input type="radio" name={group} checked={!multiple} onchange={()=>changeKind('many_to_one')}/> Just one</label>
      <label><input type="radio" name={group} checked={multiple} onchange={()=>changeKind('many_to_many')}/> Multiple</label>
    </div>
  </fieldset>
  <label>Label on the form<input type="text" bind:value={row.name} disabled={disabled || saved}/></label>
  <div class="example">
    <div class="diagram">
      <strong>{title(source) || 'One entry'}</strong>
      <svg viewBox="0 0 100 80" preserveAspectRatio="none" aria-hidden="true">
        <path d={multiple?'M0 40 C50 40 50 20 100 20 M0 40 C50 40 50 60 100 60':'M0 40 H100'}/>
      </svg>
      <div><span>{title(row.target) || 'Entry'} 1</span>{#if multiple}<span>{title(row.target) || 'Entry'} 2</span>{/if}</div>
    </div>
    Each entry can link to {multiple?'several entries':'one entry'} in {title(row.target) || 'another collection'}.
  </div>
</div>

<style>
  .choices { display:grid; gap:16px; font-size:14px }
  p { margin:0; color:#58617a }
  label,legend { display:block; font-weight:600 }
  input[type=text],select { display:block; width:100%; margin-top:6px; font-weight:400; padding:10px; border-radius:10px; border:1px solid #cbd0df }
  fieldset { margin:0; padding:0; border:0; min-width:0 }
  .options { display:flex; gap:10px; margin-top:6px }
  .options label { flex:1; border:1px solid #dce0ee; border-radius:10px; padding:12px; cursor:pointer }
  .options label:has(:checked) { border-color:#4f46e5; color:#4338ca; background:#f2f1ff }
  input { accent-color:#4f46e5 }
  .example { padding:16px; border-radius:14px; background:#f3f2ff; font-size:13px; color:#495677; overflow-wrap:anywhere }
  .diagram { display:grid; grid-template-columns:2fr 1fr 2fr; align-items:center; margin-bottom:10px; text-align:center }
  .diagram span,strong { display:block; padding:7px; background:white; border-radius:8px; font-weight:600; margin:4px 0 }
  strong { background:#4f46e5; color:white }
  svg { width:100%; height:80px; fill:none; stroke:#756aff; stroke-width:2 }
</style>
