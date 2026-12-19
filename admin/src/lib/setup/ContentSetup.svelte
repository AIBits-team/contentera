<script lang="ts">
  import { tick } from 'svelte';
  import { api, describeError, isConfirmationRequired, type PlanStep, type FieldType } from '#lib/api/index.ts';
  import { newRow, toRequest, validateForm, type FieldRow } from '#lib/collection-form.ts';
  import { newRelationRow, toRelationInputs, validateRelations, defaultOnDelete, type RelationRow } from '#lib/collection-relations.ts';
  import { requiresConfirmation, applyLabel } from '#lib/plan.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import { starters } from '#lib/starters.ts';
  import PlanView from '#lib/components/PlanView.svelte';
  import ConnectionChoices from './ConnectionChoices.svelte';
  import ConnectionCanvas from './ConnectionCanvas.svelte';

  const types: {type: FieldType; label:string; hint:string; icon:string}[] = [
    {type:'string',label:'Short answer',hint:'A title, name or location',icon:'Aa'},
    {type:'text',label:'Long answer',hint:'A description or article body',icon:'¶'},
    {type:'integer',label:'Number',hint:'A whole number, like stock on hand',icon:'#'},
    {type:'decimal',label:'Price or decimal',hint:'A price, rating or measurement',icon:'0.0'},
    {type:'timestamp',label:'Date and time',hint:'When an event starts or ends',icon:'◷'},
    {type:'boolean',label:'Yes or no',hint:'A choice such as Featured',icon:'✓'}
  ];
  const keyOf = (label:string) => label.trim().toLowerCase().replace(/[^a-z0-9]+/g,'_').replace(/^_+|_+$/g,'');
  const title = (s:string) => s.charAt(0).toUpperCase()+s.slice(1).replaceAll('_',' ');
  let step = $state(0);
  let map = $state(false);
  let name = $state('');
  let rows = $state<FieldRow[]>([]);
  let examples = $state<Record<number,string>>({});
  let links = $state<RelationRow[]>([]);
  let draft = $state(false);
  let sample = $state(true);
  let error = $state('');
  let busy = $state(false);
  let picker: HTMLDialogElement;
  let dialog: HTMLDialogElement;
  let link = $state(newRelationRow());
  let linkError = $state('');
  let plan = $state<PlanStep[]>([]);
  const id = $derived(keyOf(name));
  const fields = $derived(rows.map(r => ({...r,name:keyOf(r.name)})));
  const required = $derived(rows.filter(r=>!r.nullable).length);
  const collections = $derived((live.schema?.collections ?? []).filter(c=>(c.mode ?? 'typed')==='typed'));
  const context = $derived({source:id,fields,collections,mode:'typed' as const});
  const editing = $derived(links.some(l=>l.key===link.key));

  function go(next:number) {
    step=next;
    error='';
    map=false;
    window.scrollTo(0,0);
  }

  function choose(template:typeof starters[number]) {
    name=template.fields.length ? template.title : '';
    for(let suffix=2; name && live.schema?.collections.some(c=>c.name===keyOf(name));suffix++) {
      name=template.title+' '+suffix;
    }
    draft=template.key==='articles';
    links=[];
    examples={};
    sample=true;
    rows=template.fields.map((f,i)=>{
      const row=newRow({name:title(f.name),type:f.type,nullable:i>0});
      examples[row.key]=f.sample;
      return row;
    });
    go(1);
  }

  async function add(type:FieldType) {
    picker.close();
    const row=newRow({type,nullable:true});
    rows.push(row);
    await tick();
    const input=document.getElementById('q'+row.key);
    input?.closest('details')?.setAttribute('open','');
    input?.focus();
  }

  function move(index:number, by:number) {
    const [row]=rows.splice(index,1);
    rows.splice(index+by,0,row);
  }

  function connect(target:string, existing?:RelationRow) {
    link=existing ? {...existing} : newRelationRow({target,name:title(target)});
    linkError='';
    dialog.showModal();
  }

  function saveLink() {
    const next={...link,name:keyOf(link.name),on_delete:defaultOnDelete(link.kind)};
    const updated=editing ? links.map(l=>l.key===next.key ? next : l) : [...links,next];
    linkError=Object.values(validateRelations(updated,context))[0] ?? '';
    if (linkError) return;
    links=updated;
    dialog.close();
  }

  function request() {
    const body=toRequest(id,fields,undefined,draft);
    if(links.length) body.relations=toRelationInputs(links);
    return body;
  }

  async function submit() {
    if (busy) return;
    const errors=validateForm(id,fields,undefined,draft);
    error=errors.name || errors.fields || Object.values(errors.rows)[0] ||
      Object.values(validateRelations(links,context))[0] || '';
    if(error) return;
    busy=true;
    try {
      if(step===1) {
        plan=(await api.createCollection(request(),{dryRun:true})).plan;
        go(2);
      } else if(step===2) {
        await api.createCollection(request(),{confirm:requiresConfirmation(plan)});
        go(3);
        void live.refresh();
      }
    } catch(e) {
      if(isConfirmationRequired(e)) {
        plan=e.plan;
        go(2);
        error='The migration needs confirmation. Review the updated plan before continuing.';
      } else error=describeError(e);
    } finally { busy=false; }
  }
</script>

<svelte:head><title>Content setup · Contentera</title></svelte:head>
<div class="setup">
  <header>
    <strong class="brand"><span class="logo"></span>Contentera</strong>
    <nav aria-label="Setup progress">
      {#each ['Choose','Customize','Review'] as label,i (label)}
        {#if i}<i></i>{/if}
        <span class="step" class:active={step>=i} aria-current={step===i?'step':undefined}>
          <b>{step>i?'✓':i+1}</b>{label}
        </span>
      {/each}
    </nav>
    <div class="shortcuts">
      {#if !map && step===0}<button class="ghost compact" onclick={()=>map=true}>Relationship map</button>{/if}
      <a class="ghost compact" href="/?manage=1">Collections</a>
    </div>
  </header>
  <div class="workspace" class:wide={map}>
    {#if map}
      <div class="intro">
        <div class="eyebrow">Content setup</div>
        <h1>How content connects</h1>
        <p>Drag a + from one card onto another. Or tap the two cards’ plus buttons.</p>
      </div>
      <div class="switch">
        <button onclick={()=>map=false}>{step===1?'Form builder':'Templates'}</button>
        <strong>Relationship map</strong>
      </div>
      <ConnectionCanvas {collections} source={step===1 ? name || 'New collection' : ''} {fields} {links}
        {connect} back={()=>map=false}/>
    {:else if step===0}
      <div class="intro">
        <div class="eyebrow">Content setup</div>
        <h1>What do you want to manage?</h1>
        <p>Pick a starting point. You can change every question on the form.</p>
      </div>
      <div class="grid">
        {#each starters as template (template.key)}
          <button class="card" onclick={()=>choose(template)}>
            <span class="art" style:--bg={template.bg} style:--ink={template.ink}>
              <img src="/{template.key}.svg" alt=""/>
            </span>
            <span class="heading">{template.title}<span class="arrow" aria-hidden="true">→</span></span>
            <span class="caption">{template.subtitle}</span>
          </button>
        {/each}
      </div>
      <footer>Need custom storage or field types?
        <a class="ghost" href="/collections/new?advanced=1">Advanced editor</a></footer>
    {:else if step===1}
      <div class="intro">
        <div class="eyebrow">Customize your form</div>
        <h1>What should each entry include?</h1>
        <p>Choose what your team fills in. Select a question to change it.</p>
      </div>
      <div class="switch"><strong>Form builder</strong><button disabled={busy} onclick={()=>map=true}>Relationship map</button></div>
      <div class="split">
        <fieldset class="panel" disabled={busy}>
          <label>Collection name<input maxlength="63" placeholder="For example, Recipes" bind:value={name}/></label>
          <div class="row"><h2 class="minor">Questions</h2><small>{required} required</small></div>
          <div>
            {#each rows as row,i (row.key)}
              {@const info=types.find(t=>t.type===row.type)}
              <details class="field">
                <summary><span class="symbol">{info?.icon}</span><span class="stretch">{row.name || 'New question'} {#if !row.nullable}<span class="required">*</span>{/if}</span><small>{info?.label} ⌄</small></summary>
                <div class="edit">
                  <div class="row">
                    <label>Question<input id={'q'+row.key} maxlength="63" bind:value={row.name}/></label>
                    <label>Answer type<select bind:value={row.type} onchange={()=>delete examples[row.key]}>
                      {#each types as t (t.type)}<option value={t.type}>{t.label}</option>{/each}
                    </select></label>
                  </div>
                  <label><input type="checkbox" checked={!row.nullable} onchange={e=>row.nullable=!e.currentTarget.checked}/>Must be answered</label>
                  <div class="row">
                    <button disabled={!i} onclick={()=>move(i,-1)}>↑ Up</button>
                    <button disabled={i===rows.length-1} onclick={()=>move(i,1)}>↓ Down</button>
                    <button class="danger" onclick={()=>rows.splice(i,1)}>Remove</button>
                  </div>
                </div>
              </details>
            {:else}<p class="note">Add a question for each detail you want to collect.</p>{/each}
          </div>
          <button class="add" onclick={()=>picker.showModal()}>＋ Add question</button>
          {#each links as l (l.key)}
            <button class="add" onclick={()=>connect(l.target,l)}>{title(l.name)} → {title(l.target)}</button>
          {/each}
          <hr/>
          <label><input type="checkbox" bind:checked={draft}/>Save drafts before publishing</label>
          <details><summary>Advanced settings</summary>
            <p class="compact">API name</p><code>{id}</code>
            <p class="compact">Field names</p><code>{fields.map(f=>f.name).join(', ')}</code>
            <p class="compact">For custom storage or database types, <a href="/collections/new?advanced=1">start in the advanced editor</a>. This draft won’t transfer.</p>
          </details>
        </fieldset>
        <aside class="preview panel">
          <div class="row"><strong>Form preview</strong><button class="ghost compact" onclick={()=>sample=!sample}>{sample?'Show blank form':'Show example'}</button></div>
          {@render preview(sample)}
          <small>Try typing here. Sample answers are never saved.</small>
        </aside>
      </div>
    {:else if step===2}
      <div class="intro"><div class="eyebrow">Review</div><h1>Ready to create {name}?</h1><p>Check the form your team will use. You can still go back and edit.</p></div>
      <div class="split">
        <section class="panel" data-testid="plan-review">
          <h2>What will change</h2><p>One new collection called <strong>{id}</strong> will be added to Content.</p>
          <hr/><div class="row"><strong>Questions</strong>{rows.length} total · {required} required</div>
          <div class="row"><strong>First save</strong>{draft?'Draft':'Saved entry'}</div>
          <div class="note">No entries will be created. Sample answers are never saved.</div>
          <h2 class="minor">Migration plan</h2><PlanView {plan}/>
          {#if requiresConfirmation(plan)}<p class="danger">Review the changes above before confirming.</p>{/if}
        </section>
        {@render preview(false)}
      </div>
    {:else}
      <section class="panel end" data-testid="applied">
        <div class="symbol">✓</div><h1>{name} is ready</h1>
        <p>Your form has {rows.length} {rows.length===1?'question':'questions'}. Try creating the first entry.</p>
        <div class="controls"><button onclick={()=>go(0)}>Create another</button><a class="primary" href="/content/{id}/new">Add first entry →</a></div>
      </section>
    {/if}
    {#if !map && (step===1 || step===2)}
      {#if error}<p role="alert">{error}</p>{/if}
      <div class="controls">
        <button disabled={busy} onclick={()=>{if(step===2 || confirm('Discard this form and return to templates?')) go(step-1);}}>{step===1?'← Templates':'← Edit form'}</button>
        <button class="primary" disabled={busy} onclick={submit} data-testid={step===2?'apply':undefined}>
          {busy?'Working…':step===1?'Review form →':requiresConfirmation(plan)?applyLabel(plan):'Create collection'}
        </button>
      </div>
    {/if}
  </div>
  <dialog bind:this={picker} aria-label="Choose information">
    <div class="row"><h2>Add a question</h2><button class="ghost" onclick={()=>picker.close()}>Cancel</button></div>
    {#each types as t (t.type)}
      <button onclick={()=>add(t.type)}>{t.icon} {t.label}<small>{t.hint}</small></button>
    {/each}
    {#if collections.length}<button onclick={()=>{picker.close();connect(collections[0].name)}}>Connect content<small>Choose entries from another collection</small></button>{/if}
  </dialog>
  <dialog bind:this={dialog} aria-label="Connect content">
    <h2>Connect content</h2>
    <ConnectionChoices bind:row={link} targets={collections.map(c=>c.name)} source={name} friendly/>
    {#if linkError}<p role="alert">{linkError}</p>{/if}
    <div class="row">
      <button class="ghost" onclick={()=>dialog.close()}>Cancel</button>
      {#if editing}<button class="ghost danger" onclick={()=>{links=links.filter(l=>l.key!==link.key);dialog.close()}}>Remove</button>{/if}
      <button class="primary" onclick={saveLink}>Save connection</button>
    </div>
  </dialog>
</div>

{#snippet preview(filled:boolean)}
  <section class="paper" aria-label="Entry preview">
    <h2>{step===2?'Blank entry form':name || 'New collection'}</h2>
    <p>New entry · * Required</p>
    {#key filled}
      {#each rows as row (row.key)}
        <label>{row.name || 'New question'}{row.nullable?'':' *'}
          {#if row.type==='text'}<textarea value={filled?examples[row.key]??'':''}></textarea>
          {:else if row.type==='boolean'}<select><option>Yes</option><option>No</option></select>
          {:else}<input type={row.type==='timestamp'?'datetime-local':row.type==='string'?'text':'number'} step={row.type==='decimal'?'any':undefined} value={filled?examples[row.key]??'':''}/>{/if}
        </label>
      {/each}
    {/key}
    {#each links as l (l.key)}<label>{title(l.name)}<select disabled><option>Choose {l.kind==='many_to_one'?'one':'multiple'} from {title(l.target)}</option></select></label>{/each}
    <span class="pill">{draft?'Save draft':'Save entry'}</span>
  </section>
{/snippet}

<style>
/* Match the light setup prototype, including nested kit controls in dark mode. */
.setup {
  --bg: #f5f6fa;
  --surface: #ffffff;
  --surface-2: #eef0f6;
  --border: #dcdfe9;
  --text: #111827;
  --text-muted: #5b6272;
  --accent: #4f46e5;
  --accent-contrast: #ffffff;
  --focus: #2563eb;
  --ok-bg: #dcfce7;
  --ok-fg: #14532d;
  --warn-bg: #fef3c7;
  --warn-fg: #78350f;
  --danger-bg: #fee2e2;
  --danger-fg: #7f1d1d;
  --info-bg: #dbeafe;
  --info-fg: #1e3a8a;
}


*{box-sizing:border-box}
.setup{min-height:100vh;color-scheme:light;margin:0;background:#f5f6fa;color:#171c32;font:15px/1.5 Inter,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;--p:#4f46e5;--dim:#60697e;--line:#e0e3ee}
header,.row,nav,.brand,.step,.controls{display:flex;align-items:center;gap:12px}
header{padding:18px 4vw;background:white;border-bottom:1px solid var(--line);justify-content:space-between}
.brand{font-size:20px;letter-spacing:-.8px;gap:9px}
.logo{background:#111827;width:31px;height:31px;border-radius:10px;border:9px solid #111827;box-shadow:inset 0 0 0 5px #a9a5ff}
p,small{color:var(--dim)}
small{font-size:13px}
nav{justify-content:center;gap:16px}
.step{font-weight:600;font-size:14px;gap:8px;color:var(--dim)}
.step b{border-radius:50%;display:grid;place-items:center;width:28px;height:28px;background:#eef0f5}
.active{color:var(--p)}
.active b{background:var(--p);color:white}
nav i{width:39px;height:1px;background:var(--line)}
.workspace{max-width:1100px;padding:0 28px;margin:44px auto 70px}
h1,h2,p{margin:0}
h1{font-size:clamp(29px,3.2vw,40px);letter-spacing:-1.7px;line-height:1.2;margin:8px 0 10px}
h2{font-size:21px;letter-spacing:-.6px}
.minor{font-size:16px}
p{line-height:1.55}
.eyebrow{font-size:12px;color:var(--p);text-transform:uppercase;font-weight:750;letter-spacing:1.5px}
.intro{margin-bottom:29px}
.intro p{font-size:16px}
button,input,select,textarea{font:inherit;color:inherit}
button,summary{cursor:pointer}
button{background:white;border:1px solid var(--line);border-radius:11px;padding:10px 16px;font-weight:600}
button:hover{background:#f0efff;color:#3730a3}
button:focus-visible,summary:focus-visible,input:focus,textarea:focus,select:focus{outline:3px solid #a9a5ff;outline-offset:2px}
.primary{background:var(--p);color:white;border-color:var(--p);box-shadow:0 3px 8px #4f46e52b}
.primary:hover{background:#3730a3;color:white}
.ghost{border:none;background:transparent;color:var(--p);padding:7px 10px}
button:disabled{opacity:.45;cursor:default}
.grid,.split{display:grid;grid-template-columns:repeat(3,1fr);gap:18px}
.card,.panel{background:white;border-radius:22px;border:1px solid var(--line);padding:23px;box-shadow:0 6px 19px #342d7f06}
.card{display:block;padding:10px 10px 20px;text-align:left;font-weight:400;transition:.16s}
.card:hover{color:inherit;background:white;border-color:#8882ed;box-shadow:0 8px 24px #4f46e51c;transform:translateY(-2px)}
.art{border-radius:15px;display:grid;place-items:center;height:123px;overflow:hidden;background:var(--bg);color:var(--ink);position:relative}
.art:before,.art:after{content:"";position:absolute;width:162px;height:162px;border-radius:50%;border:1px solid currentColor;opacity:.12}
.art:after{width:205px;height:205px}
.art img{z-index:1;height:117px;filter:drop-shadow(0px 7px 6px #2b21571a)}
.card .heading{margin:15px 11px 4px}
.card .caption{margin:0 11px;font-size:14px}
.arrow{float:right;font-weight:400;color:var(--p)}
.row,.controls{justify-content:space-between}
.split{grid-template-columns:1.25fr 1fr;align-items:start;gap:24px}
.panel{padding:25px}
.controls{margin-top:24px}
.panel>*+*{margin-top:17px}
input:not([type=checkbox]),select,textarea{border-radius:10px;padding:10px 12px;border:1px solid #cbd0df;background:white;display:block;width:100%;min-width:0;margin-top:5px;font-weight:400}
textarea{resize:vertical;min-height:92px}
label{display:block;font-size:14px;font-weight:600}
input[type=checkbox]{accent-color:var(--p);width:17px;height:17px;vertical-align:middle;margin:0 6px 2px 0}
.field{border:1px solid var(--line);border-radius:13px;margin:9px 0;overflow:hidden}
.field summary{display:flex;gap:12px;align-items:center;padding:12px;list-style:none}
.field summary::-webkit-details-marker{display:none}
.field summary:hover{background:#f7f7fc}
.field[open] summary{background:#f6f6ff}
.symbol{width:32px;height:32px;display:grid;place-items:center;font-size:14px;background:#ededff;border-radius:9px;color:#4338ca;flex-shrink:0}
.stretch{flex:1;min-width:0;overflow-wrap:anywhere}
.edit{padding:14px;display:grid;gap:13px}
.edit .row>*{flex:1;min-width:0}
.edit button{font-size:13px;padding:7px}
.danger{color:#b42336}
.add{border:1px dashed #9892eb;color:var(--p);background:#fafaff;width:100%}
.panel hr{border:none;border-top:1px solid var(--line)}
.preview{position:sticky;top:20px;background:#ebeafa;border:none;padding:19px}
.paper{background:white;border-radius:15px;padding:22px;box-shadow:0 4px 16px #17166409}
.paper label{margin-top:16px;overflow-wrap:anywhere}
.paper p{font-size:13px}
.paper h2{overflow-wrap:anywhere}
.pill{padding:4px 10px;border-radius:15px;background:#e0f6ee;color:#14664b;font-size:12px;font-weight:650}
.note{padding:14px;background:#f4f5fa;border-radius:12px;font-size:14px;color:#4f586e}
.required{color:#b42336}
summary{font-weight:600}
code{font-size:13px;overflow-wrap:anywhere}
dialog{background:white;border:none;border-radius:22px;width:min(460px,92vw);padding:25px;color:inherit}
dialog::backdrop{background:#12152e66}
dialog:first-of-type button:not(.ghost){width:100%;text-align:left;margin-top:10px}
dialog small{display:block;font-weight:400}
[role=alert]{color:#a92239;font-size:14px}
.end{text-align:center;max-width:610px;margin:9vh auto}
.end .controls{justify-content:center;flex-wrap:wrap}
.end .symbol{margin:auto;width:55px;height:55px;font-size:27px;background:#ddf8eb;color:#17734d}
.end h1{overflow-wrap:anywhere}
footer{text-align:center;color:var(--dim);font-size:13px;margin:24px 0}
.compact{font-size:13px}

@media(max-width:860px){.grid{grid-template-columns:1fr 1fr}
header{flex-wrap:wrap}
nav{order:3;flex-basis:100%;padding-top:9px}
.split{grid-template-columns:1fr}
.preview{position:static}
.workspace{margin-top:26px}
.panel{padding:18px}
}
@media(max-width:580px){.grid{grid-template-columns:1fr}
.art{height:94px}
.art img{height:87px}
.workspace{padding:0 15px}
.step{font-size:12px;gap:5px}
nav{gap:6px}
nav i{width:12px}
.step b{width:22px;height:22px}
.field summary{gap:8px;padding:10px}
.edit .row{flex-wrap:wrap}
.edit .row label{flex-basis:100%}
.controls button{font-size:14px;padding:10px}
.card .heading{margin-top:9px}
.card{padding-bottom:14px}
}
@media(prefers-reduced-motion:reduce){*{transition:none!important}
}


  .workspace { overflow-wrap:anywhere; position:relative; padding-bottom:48px; margin-bottom:0 }
  .wide { max-width:1230px }
  .shortcuts { display:flex; flex-wrap:wrap; align-items:center }
  header { flex-wrap:wrap }
  @media(min-width:980px) { header { display:grid; grid-template-columns:1fr auto 1fr } .shortcuts { justify-content:flex-end } }
  @media(max-width:500px) { .shortcuts { width:100%; justify-content:space-between } }
  .switch { position:absolute; top:6px; right:28px; display:flex; align-items:center; background:#e8eaf3; border-radius:13px; padding:4px; font-size:14px }
  .switch button { color:var(--dim); background:none; border:0 }
  .switch strong { padding:9px 14px; background:white; border-radius:10px; color:var(--p) }
  .setup fieldset { margin:0; min-width:0 }
  .setup a { text-decoration:none; font-weight:600 }
  a.primary { padding:10px 16px; border-radius:11px }
  .heading,.caption { display:block }
  .heading { font-size:21px; font-weight:bold; letter-spacing:-.6px }
  .caption { color:var(--dim) }
  .pill { display:inline-block; margin-top:20px }
  dialog > .row { margin-top:18px }
  .panel,.paper,.card { min-width:0; overflow-wrap:anywhere }
  .preview { max-height:calc(100vh - 40px); overflow:auto }
  [role=alert] { margin-top:20px }
  @media(max-width:1040px){.switch { position:static; width:fit-content; margin-bottom:18px }}
  @media(max-width:860px){.preview { max-height:none }}
</style>
