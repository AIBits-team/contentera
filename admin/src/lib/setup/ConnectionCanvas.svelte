<script lang="ts">
  import NavIcon from '#lib/components/NavIcon.svelte';
  import { tick } from 'svelte';
  import type { Collection } from '#lib/api/index.ts';
  import type { RelationRow } from '#lib/collection-relations.ts';
  import RelationSettings from '#lib/components/RelationSettings.svelte';

  let {collections,source,fields,links,connect:editDraft,back}:{
    collections:Collection[]; source:string; fields:{name:string}[]; links:RelationRow[];
    connect:(target:string,existing?:RelationRow)=>void; back:()=>void;
  }=$props();

  const draftId='@draft';
  let focus=$state('');
  let search=$state('');
  let editor=$state<RelationSettings>();
  const saved=$derived(collections.find(c=>c.name===focus) ?? collections.find(c=>c.relations?.length) ?? collections[0]);
  const center=$derived(source ? draftId : saved?.name);
  const outgoing=$derived(source ? links : saved?.relations ?? []);
  const targets=$derived(collections.filter(c=>c.name!==center && c.name.includes(search.trim().toLowerCase()))
    .map(c=>({...c,matches:outgoing.filter(l=>l.target===c.name)}))
    .sort((a,b)=>b.matches.length-a.matches.length));
  const right=$derived(Math.ceil(targets.length/2));
  const height=$derived(Math.max(400,right*170+40));
  const pretty=(name:string)=>name.charAt(0).toUpperCase()+name.slice(1).replaceAll('_',' ');
  const y=(i:number)=>height/2+((i<right?i:i-right)-((i<right?right:targets.length-right)-1)/2)*170;

  async function connect(from:string,to:string) {
    message='';
    if(source) {
      if(from===draftId || to===draftId) editDraft(from===draftId ? to : from);
      else message='Choose the new collection as one end of the connection.';
      return;
    }
    focus=from;
    await tick();
    editor?.openAdd(to);
  }

  function edit(name:string) {
    const draft=links.find(l=>l.name===name);
    const relation=saved?.relations?.find(l=>l.name===name);
    if(source && draft) editDraft(draft.target,draft);
    else if(relation) editor?.openEdit(relation);
  }

  function centerView(node: HTMLElement) {
    node.scrollLeft=(node.scrollWidth-node.clientWidth)/2;
  }

  let message=$state('');
  let canvas = $state<HTMLDivElement>()!;
  let selected = $state('');
  let hover = $state('');
  let drag = $state<{ name: string; x: number; y: number; startX: number; startY: number; moved: boolean } | null>(null);

  function clear() {
    drag = null;
    hover = selected = '';
  }

  function choose(name: string) {
    if (selected && selected !== name) {
      connect(selected, name);
      clear();
    } else selected = selected ? '' : name;
  }

  function start(event: PointerEvent, name: string) {
    if (!event.isPrimary || event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    const rect = canvas.getBoundingClientRect();
    const x = event.clientX - rect.left;
    const y = event.clientY - rect.top;
    drag = { name, x, y, startX: x, startY: y, moved: false };
  }

  function move(event: PointerEvent) {
    if (!drag || !event.isPrimary) return;
    const rect = canvas.getBoundingClientRect();
    drag.x = event.clientX - rect.left;
    drag.y = event.clientY - rect.top;
    if (Math.hypot(drag.x - drag.startX, drag.y - drag.startY) > 5) drag.moved = true;
    hover = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>('[data-node]')?.dataset.node ?? '';
  }

  function release(event: PointerEvent) {
    if (!drag || !event.isPrimary) return;
    move(event);
    if (drag.moved) {
      if (hover && hover !== drag.name) connect(drag.name, hover);
      clear();
    } else {
      choose(drag.name);
      drag = null;
      hover = '';
    }
  }
</script>

{#snippet handle(name: string)}
  <button type="button" class="handle" aria-label="Connect from {name===draftId?source:name}" aria-pressed={selected === name}
    onpointerdown={e => start(e,name)} onpointermove={move} onpointerup={release}
    onpointercancel={clear} onclick={e => { if (!e.detail) choose(name); }}>+</button>
{/snippet}


{#snippet card(id:string, name:string, rows:readonly {name:string}[], main:boolean)}
  <div class="node" class:main class:active={hover===id || selected===id} data-node={id}>
    <strong><span class="icon"><NavIcon name={/author|team|user|people/i.test(name)?'user':/book/i.test(name)?'book':main?'doc':'db'}/></span>{pretty(name)}</strong>
    <div class="fields">{rows.slice(0,3).map(f=>pretty(f.name)).join(' · ') || 'No fields yet'}</div>
    {#if selected && selected!==id}
      <button onclick={()=>choose(id)}>Connect here</button>
    {:else if main && source}
      <button onclick={back}>Edit form →</button>
    {:else if !source && !main}
      <button onclick={()=>{clear();focus=id}}>View connections</button>
    {:else}
      <small>{main ? outgoing.length+' outgoing' : 'Connect with +'}</small>
    {/if}
    {@render handle(id)}
  </div>
{/snippet}

{#if collections.length>5}
  <label>Find a collection <input type="search" bind:value={search} placeholder="Filter cards"/></label>
{/if}
{#if selected || message}
  <p role="status">{selected ? 'Choose another + to connect.' : message} <button onclick={()=>{clear();message=''}}>Cancel</button></p>
{/if}
{#if !targets.length}
  <p>{search?'No matching collections.':'Add another typed collection to create a connection.'}</p>
{/if}
{#if center}
  <div class="scroll" use:centerView>
    <div class="canvas" bind:this={canvas} style:height={height+'px'}>
      <svg aria-hidden="true" width="100%" height={height} viewBox="0 0 1000 {height}" preserveAspectRatio="none">
        {#each targets as c,i (c.name)}
          {@const dir=i<right?1:-1}
          {#each c.matches as link,j (link.name)}
            {@const end=y(i)+(j-(c.matches.length-1)/2)*Math.min(12,60/c.matches.length)}
            <path class:many={link.kind==='many_to_many'} d="M {500+dir*115} {height/2} C {500+dir*180} {height/2} {500+dir*180} {end} {500+dir*250} {end}"/>
          {/each}
        {/each}
      </svg>
      <div class="center">{@render card(center,source || center,source ? fields : saved?.fields ?? [],true)}</div>
      {#each targets as c,i (c.name)}
        <div class="side" class:left={i>=right} style:top={y(i)+'px'}>
          {@render card(c.name,c.name,c.fields,false)}
        </div>
        {#if c.matches.length}
          <div class="labels" class:left={i>=right} style:top={y(i)+'px'}>
            {#each c.matches as link (link.name)}
              <button class:many={link.kind==='many_to_many'} onclick={()=>edit(link.name)}>
                {link.kind==='many_to_many'?'Multiple':'One'} · {pretty(link.name)}
              </button>
            {/each}
          </div>
        {/if}
      {/each}
      {#if drag?.moved}
        <svg aria-hidden="true" width="100%" height={height}>
          <line x1={drag.startX} y1={drag.startY} x2={drag.x} y2={drag.y}/>
        </svg>
      {/if}
    </div>
  </div>
  <div class="actions"><span>Showing links from {pretty(source || center)}. Select a line label to edit it.</span>
    <button onclick={back}>{source?'Edit form':'Templates'} →</button>
  </div>
  {#if !source && saved}
    {#key saved.name}
      <h2>Manage connections</h2>
      <RelationSettings guided bind:this={editor} collection={saved} {collections}/>
    {/key}
  {/if}
{/if}

<style>
  .scroll { overflow:auto; border:1px solid #dfe3f0; border-radius:22px; background:radial-gradient(#dce1ee 1px,transparent 1px) 0 0/17px 17px,#fbfcff }
  .canvas { position:relative; min-width:840px }
  svg { position:absolute; inset:0; stroke:#645aff; stroke-width:2; fill:none; pointer-events:none }
  path.many { stroke:#139875; stroke-dasharray:6 5 }
  .center,.side,.labels { position:absolute; transform:translate(-50%,-50%); width:21%; left:85.5% }
  .side.left { left:14.5% }
  .center { top:50%; left:50%; width:24% }
  .node { border:1px solid #dfe3f0; background:white; border-radius:17px; padding:14px; box-shadow:0 5px 20px #1820500a; position:relative }
  .main,.active { border:2px solid #645aff; box-shadow:0 8px 30px #4f46e51c }
  strong,.fields { display:block; overflow:hidden; text-overflow:ellipsis; white-space:nowrap }
  .fields,small,.actions { font-size:13px; color:#55617c }
  .fields { padding:12px 0; border-bottom:1px solid #e8ebf3; margin-bottom:8px }
  .icon { vertical-align:middle; display:inline-grid; place-items:center; border-radius:9px; width:32px; height:32px; background:#eae9ff; margin-right:9px; color:#5448cc }
  .side .icon { background:#dfefff; color:#215787 }
  .side.left .icon { background:#ffe7d5; color:#9b4915 }
  button { border:none; font-size:13px; font-weight:600; color:#473bd7; background:transparent; padding:0 }
  .node .handle,.actions button { background:#4f46e5; color:white; padding:11px 17px; border-radius:11px }
  .node .handle { position:absolute; right:-16px; top:calc(50% - 16px); border-radius:50%; width:32px; height:32px; border:3px solid white; box-shadow:0 0 0 1px #aaa6ff; font-size:20px; padding:0; touch-action:none; cursor:crosshair }
  .labels { width:11%; left:68.7%; max-height:140px; overflow:auto; display:grid; gap:4px; justify-items:center }
  .labels.left { left:31.6% }
  .labels button { background:#edecff; border-radius:18px; padding:6px 8px; font-size:12px; overflow-wrap:anywhere; max-width:100% }
  button.many { color:#04614c; background:#def9f0 }
  .actions { display:flex; flex-wrap:wrap; gap:12px; justify-content:space-between; align-items:center; margin:16px 0 }
  label { display:block; margin-bottom:12px }
</style>
