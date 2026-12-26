<script lang="ts">
  import WidgetReview from './WidgetReview.svelte';
  import Pairing from './Pairing.svelte';
  import {archive,positions,animateChange,type RecordLine} from './timeline';
  import {partialCopy,externalCopy,structural,type Change} from '../website/living';
  import { onMount, tick, untrack } from 'svelte';
  import type { Focus } from './workspace';
  let {
    targets,preview,archiveKey='',
    advanced,
    current = () => 0,
    canvas = false,
    checks = []
  }: {
    targets: () => Focus[];
    preview?:(changes:Change[])=>void;
    archiveKey?:string;
    advanced?: () => void;
    current?: () => number;
    canvas?: boolean;
    checks?: string[];
  } = $props();
  type Entry = {
    time:number; target: Focus;
    request: string;
    value: string;
    state: 'Waiting' | 'Applied' | 'Declined' | 'Undone';
    undo?: () => void;
  };
  let heard = $state(''),
    applied = $state<Entry[]>([]);
  let chat = $state(false),
    listen = $state(false),
    inline = $state(false),
    activity = $state(false);
  let focus = $state.raw<Focus>(),
    jobs = $state.raw<Focus[]>([]),
    history = $state<Entry[]>([]);
  let pending = $derived(history.filter((e) => e.state === 'Waiting'));
  let request = $state(''),
    partial = $state(''),
    message = $state(''),
    choices = $state<string[]>([]);
  let controller = $state.raw<AbortController>(),
    box = $state<HTMLElement>(),
    input = $state<HTMLTextAreaElement>();
  let top = $state(0),
    left = $state(0),
    timer: ReturnType<typeof setTimeout>;
  let past=$state<RecordLine[]>([]),remember=$state(''),storageError=$state(false);
  let remote=$state.raw<Focus>(),client=$state(''),remoteTimer:ReturnType<typeof setTimeout>;
  let total=$state(0),showPreview=$state(true),cursor=$state({x:0,y:0}),step=$state(0);
  const active=$derived(controller?focus:remote);
  const phase=$derived(controller?(partial?'Working':'Thinking'):remote?'Working':pending.length?'Review':listen?'Listening':'Idle');
  const streamed=$derived(canvas&&focus&&partial?partialCopy(focus.before,partial):'');
  const selectedEntry=$derived(pending[step]??pending[0]);
  const currentLines=$derived(history.map(e=>{
    let result=e.value;
    if(canvas&&!structural.includes(result)){
      const data=JSON.parse(result.replace(/^Add text below\n/,''));
      result=[data.heading,data.text,data.color,data.width?data.width+'%':''].filter(Boolean).join(' · ');
    }
    return {time:e.time,label:e.target.label,request:e.request.slice(0,1200),state:e.state,result:result.slice(0,1500)}
  }));
  $effect(()=>{
    if(!archiveKey)return;
    try{past=archive(localStorage,archiveKey);remember=archiveKey}catch{storageError=true}
  });
  $effect(()=>{
    if(!archiveKey||remember!==archiveKey)return;
    try{archive(localStorage,archiveKey,[...currentLines,...past])}catch{storageError=true}
  });
  function clearPast(){
    past=[];history=history.filter(e=>e.state==='Waiting');applied=[];
  }
  function receive(p:Record<string,unknown>,id:number){
    if(!p||typeof p.widget!=='string')return 'Invalid proposal';
    const t=targets().find(t=>t.key===p.widget);
    if(!t)return 'Widget unavailable';
    const source=['Codex','Claude Code','Gemini'].includes(String(p.client))?String(p.client):'MCP';
    if(p.operation==='cancel'){remote=undefined;return 'Stopped'}
    if(controller||pending.some(e=>e.target.key===t.key))return 'Busy. Wait for review.';
    clearTimeout(remoteTimer);
    if(p.operation==='working'){
      client=source;remote=t;remoteTimer=setTimeout(()=>remote=undefined,30000);return 'Working';
    }
    remote=undefined;
    const value=externalCopy(t.before,p);
    const note=typeof p.note==='string'?p.note.slice(0,300):'';
    history.unshift({time:Date.now(),target:t,request:source+' · '+id+' · '+(note||String(p.operation)),value,state:'Waiting'});
    step=0;showPreview=true;focus=t;
    return 'Waiting for approval';
  }
  function locateCursor(){
    const t=active??selectedEntry?.target;
    if(!canvas||!t)return;
    const node=document.querySelector<HTMLElement>('[data-agent-widget="'+CSS.escape(t.key)+'"]')??t.element;
    const r=node.getBoundingClientRect();
    cursor={x:Math.max(10,Math.min(innerWidth-245,r.left+14)),y:Math.max(75,Math.min(innerHeight-92,r.top+12))};
  }
  function visit(){
    const t=active??selectedEntry?.target;
    if(!t)return;
    const node=document.querySelector<HTMLElement>('[data-agent-widget="'+CSS.escape(t.key)+'"]');
    node?.scrollIntoView({block:'nearest',behavior:'instant'});
    locateCursor();
  }
  $effect(()=>{
    if(!canvas||!preview)return;
    const changes=showPreview?pending.map(e=>({key:e.target.key,value:e.value})).reverse():[];
    if(showPreview&&streamed&&focus)changes.push({key:focus.key,value:(request==='Add text below'?'Add text below\n':'')+streamed});
    const before=positions();
    untrack(()=>preview?.(changes));
    void tick().then(()=>{animateChange(before);locateCursor()});
  });
  $effect(()=>{
    if(canvas&&(active||selectedEntry))void tick().then(visit);
  });
  function anchor() {
    locateCursor();
    if (!focus) return;
    const r = focus.element.getBoundingClientRect();
    left = Math.max(10, Math.min(innerWidth - 374, r.left));
    const h = box?.offsetHeight || 240;
    top = Math.max(
      10,
      Math.min(innerHeight - h - 10, r.bottom + h + 12 < innerHeight ? r.bottom + 8 : r.top - h - 8)
    );
  }
  function pick(t?: Focus) {
    if (controller) return;
    focus = t;
    choices = [];
    message = '';
    activity = false;
    if (!chat) inline = !!t;
    void tick().then(anchor);
    anchor();
  }
  export function open() {
    clearTimeout(timer);
    if (!controller && !pending.length && !request && !inline) focus = targets()[current()] ?? targets()[0];
    chat = true;
    inline = false;
    activity = false;
    void tick().then(() => input?.focus());
  }
  function track(e: Event) {
    clearTimeout(timer);
    heard = '';
    if (!listen || controller || chat || request || pending.length || box?.contains(document.activeElement))
      return;
    const node = e.target;
    if (!(node instanceof Element) || node.closest('.aw')) return;
    heard = targets().find((t) => t.element.contains(node))?.label ?? '';
    timer = setTimeout(() => {
      if (listen && !controller && !chat) {
        heard = '';
        pick(targets().find((t) => t.element.contains(node)));
      }
    }, 450);
  }
  function toggle() {
    heard = '';
    listen = !listen;
    clearTimeout(timer);
    heard = '';
    if (!listen && !controller) inline = false;
  }
  function stop() {
    controller?.abort();
    controller = undefined;
    partial = '';
    message = 'Paused. Edit your request or resume.';
  }
  async function run(prompt = request, resume = false) {
    if (controller || !prompt.trim()) return;
    clearTimeout(timer);
    if (!resume)
      jobs = choices.length ? targets().filter((t) => choices.includes(t.key)) : focus ? [focus] : [];
    if (!jobs.length) return;
    if (jobs.some((t) => pending.some((e) => e.target.key === t.key))) {
      message = 'Review the waiting suggestion for this target first.';
      return;
    }
    const work = new AbortController();
    controller = work; total=jobs.length;step=0;showPreview=true;
    message = '';
    request = prompt;
    try {
      while (jobs.length) {
        const target = jobs[0];
        focus = target;
        partial = '';
        const value = await target.generate(prompt, work.signal, (d) => {
          if (!work.signal.aborted) partial += d;
        });
        if (work.signal.aborted) return;
        history.unshift({ time:Date.now(),target, request: prompt, value, state: 'Waiting' });
        jobs = jobs.slice(1);
      }
      request = '';
      choices = [];
    } catch (e) {
      if (!work.signal.aborted) message = String(e);
    } finally {
      if (controller === work) {
        controller = undefined;
        partial = '';
      }
    }
  }
  function decide(e: Entry, accept: boolean) {
    message = '';
    try {
      if (accept) {
        e.undo = e.target.apply(e.value);
        e.state = 'Applied';
        applied.push(e);
      } else e.state = 'Declined';
      if (focus?.key === e.target.key) focus = targets().find((t) => t.key === e.target.key) ?? targets()[0];
      step=0;
      if (!pending.length && !chat) inline = false;
    } catch (err) {
      message = String(err);
    }
  }
  function undo() {
    const e = applied.at(-1);
    if (!e) return;
    try {
      e.undo?.();
      e.state = 'Undone';
      applied.pop();
      focus = targets().find((t) => t.key === e.target.key);
      message = 'Change undone.';
    } catch (err) {
      message = String(err);
      inline = !chat;
    }
  }
  function key(e: KeyboardEvent) {
    if (document.querySelector('dialog[open]')) return;
    const mod = e.metaKey || e.ctrlKey,
      k = e.key.toLowerCase();
    if (mod && k === 'j') toggle();
    else if (mod && k === 'enter' && e.shiftKey && pending[0] && !controller) decide(pending[0], true);
    else if (mod && k === 'enter' && !e.shiftKey) {
      if (!chat && !inline)
        pick(targets().find((t) => t.element.contains(document.activeElement)) ?? targets()[current()]);
      else if (request.trim()) void run();
      void tick().then(() => input?.focus());
    } else if (mod && k === 'k' && (chat || inline)) input?.focus();
    else if (
      mod &&
      k === 'z' &&
      !e.shiftKey &&
      applied.length>0 &&
      !(e.target as Element)?.closest('input,textarea,[contenteditable]')
    )
      undo();
    else if (k === 'escape') {
      if (inline) inline = false;
      else if (chat) chat = false;
      else if (controller) stop();
      else if (listen) toggle();
      else return;
    } else return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }
  onMount(() => {
    window.addEventListener('keydown', key, true);
    window.addEventListener('scroll', anchor, true);
    return () => {
      clearTimeout(timer);
      clearTimeout(remoteTimer);preview?.([]);controller?.abort();
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('scroll', anchor, true);
    };
  });
  $effect(() => {

    const marked = [] as HTMLElement[];
    function mark(t: Focus, state: string) {
      const n=canvas?document.querySelector<HTMLElement>('[data-agent-widget="'+CSS.escape(t.key)+'"]'):t.element;
      if(n){n.dataset.agentState=state;marked.push(n)}
      if (canvas)
        for (const n of document.querySelectorAll<HTMLElement>('[data-agent-layer]'))
          if (n.dataset.agentLayer === t.key) {
            n.dataset.agentState = state;
            marked.push(n);
          }
    }
    if (focus && (inline || chat || controller)) mark(focus, controller ? 'working' : 'selected');
    if(remote)mark(remote,'working');
    for(const e of pending)mark(e.target,'waiting');
    return () => {
      for (const n of marked) delete n.dataset.agentState;
    };
  });
</script>

<svelte:window onpointerover={track} onfocusin={track} onpointerup={track} onresize={anchor} />
<div class="aw" class:widgetAgent={canvas}>
  {#if canvas && (active || selectedEntry)}
    <div class="pointer" class:busy={!!active} style:left={cursor.x+'px'} style:top={cursor.y+'px'}>
      {#if active}
        <span>➤ {controller?phase:client} · {active.label}</span>
        {#if controller}<button onclick={stop}>Pause</button>{/if}
      {:else if selectedEntry}
        {#if pending.length>1}<button aria-label="Next change" onclick={()=>step=(step+1)%pending.length}>{pending.indexOf(selectedEntry)+1}/{pending.length} →</button>{/if}
        <button onclick={()=>showPreview=!showPreview}>{showPreview?'Original':'Preview'}</button>
        <button onclick={()=>decide(selectedEntry,true)}>Accept</button>
        <button onclick={()=>decide(selectedEntry,false)}>Revert</button>
      {/if}
    </div>
  {/if}
  {#if !chat}
    <div class="dock" data-phase={phase}>
      <button aria-pressed={listen} title="Point at content to get suggestions • ⌘J" onclick={toggle}>
        {listen ? heard || 'Listening' : 'Listen'}
      </button>
      <button
        class="orb"
        title={phase==='Idle'?'Ask AI':phase}
        aria-label="Ask AI"
        class:waiting={pending.length > 0}
        class:working={!!active}
        onclick={open}
      >
        <span aria-hidden="true">✦</span>{#if pending.length}<b>{pending.length}</b>{/if}
      </button>
    </div>
  {/if}
  {#if chat || inline || canvas}
    <section hidden={!chat&&!inline}
      aria-label="Editing assistant"
      bind:this={box}
      class:inline
      style:top={inline ? top + 'px' : undefined}
      style:left={inline ? left + 'px' : undefined}
    >
      <header>
        <strong>✦ {chat ? 'Contentera AI' : focus?.label}</strong>
        {#if chat}<button onclick={() => (activity = !activity)}>
            {activity ? 'Chat' : 'Activity'} ({history.length+past.length})
          </button>{/if}
        <button
          aria-label="Close assistant"
          onclick={() => {
            chat = false;
            inline = false;
          }}
        >
          ×
        </button>
      </header>
      {#if canvas}
        <Pairing visible={chat&&!activity} widgets={()=>targets().slice(0,80).map(({key,label})=>({key,label}))} {receive} status={()=>history.slice(0,10).map(e=>e.target.key+' '+e.state).join(', ')}/>
      {/if}
      {#if chat||inline}
      {#if chat && !activity}
        <small>
          Review before applying · <button
            aria-pressed={listen}
            onclick={() => {
              toggle();
              if (listen) chat = false;
            }}
          >
            Listen ⌘J
          </button>
        </small>
        {#if canvas}
          {#if advanced && !controller}<button
              onclick={() => {
                chat = false;
                advanced?.();
              }}
            >
              Design & layout tools
            </button>{/if}
          <details open={!pending.length}>
            <summary>
              {choices.length ? choices.length + ' widgets' : (focus?.label ?? 'Choose widgets')}
            </summary>
            <div class="list">
              {#each targets() as t (t.key)}<label>
                  <input type="checkbox" value={t.key} bind:group={choices} disabled={!!controller} />
                  {t.label}
                </label>{/each}
            </div>
          </details>
        {:else}
          <select
            aria-label="Edit field"
            disabled={!!controller}
            value={focus?.key}
            onchange={(e) => pick(targets().find((t) => t.key === e.currentTarget.value))}
          >
            {#each targets() as t (t.key)}<option value={t.key}>{t.label}</option>{/each}
          </select>
          <details>
            <summary>Publishing check</summary>{#each checks as name (name)}<button
                onclick={() => pick(targets().find((t) => t.key === name))}
              >
                Complete {name}
              </button>{:else}All required text fields are filled.{/each}
          </details>
        {/if}
      {/if}
            {#if activity}
        <small>{storageError?'Browser storage unavailable.':archiveKey?'Last 50 changes on this browser.':'Save the site to keep its history.'}</small>
        {#if past.length||history.length>pending.length}<button onclick={clearPast}>Clear history</button>{/if}
      {/if}
      {#if chat&&!activity&&!pending.length&&!controller}
        {#each [...currentLines,...past].slice(0,3).reverse() as line,i (i)}
          <div class="thread"><small>{line.label} · {line.state}</small><p>{line.request}</p><p>{line.result}</p></div>
        {/each}
      {/if}
      {#if activity && !history.length&&!past.length}<p>Changes you review will appear here.</p>{/if}
      {#each activity ? history : pending as entry (entry)}
        <article>
          <strong>{entry.target.label} · {entry.state}</strong>
          {#if canvas}<small>
              · {structural.includes(entry.value)
                ? entry.value
                : entry.value.startsWith('Add text below')
                  ? 'Add'
                  : 'Edit'}
            </small>{/if}
          <p>{entry.request}</p>
          <small>Before</small>{#if canvas}<WidgetReview value={entry.target.before} readonly />{:else}<p>
              {entry.target.before || 'Empty'}
            </p>{/if}
          {#if entry.state === 'Waiting'}
            {#if canvas}<WidgetReview bind:value={entry.value} />{:else}<textarea
                aria-label="Proposed change"
                rows={canvas ? 5 : 3}
                bind:value={entry.value}></textarea>{/if}
            <button
              class="primary"
              disabled={!!controller || !entry.value.trim()}
              onclick={() => decide(entry, true)}
            >
              Apply
            </button>
            <button disabled={!!controller} onclick={() => decide(entry, false)}>Decline</button>
          {:else if canvas}<WidgetReview value={entry.value} readonly />{:else}<p>{entry.value}</p>{/if}
        </article>
      {/each}
      {#if activity}
        {#each past as line,i (i)}
          <article><strong>{line.label} · {line.state==='Waiting'?'Unapplied':line.state}</strong>
            <small>{new Date(line.time).toLocaleString()}</small><p>{line.request}</p><p>{line.result}</p>
            <button onclick={()=>{request=line.request;activity=false}}>Reuse prompt</button>
          </article>
        {/each}
      {/if}
      {#if applied.length>0}<button disabled={!!controller} onclick={undo}>
          ↶ Undo last change
        </button>{/if}
      <div role="status">{message}</div>
      {#if controller}
        <p>{request}</p>
        <strong>✦ {phase} · {total-jobs.length+1} of {total}</strong>
        <progress value={total-jobs.length} max={total}></progress>
        <small>{focus?.label}</small>
        {#if streamed}<p>{JSON.parse(streamed).heading} {JSON.parse(streamed).text}</p>{/if}
        {#if !canvas}<p>{partial.slice(-260)}</p>{/if}<button onclick={stop}>Stop</button><button
          onclick={() => {
            stop();
            void tick().then(() => input?.select());
          }}
        >
          Redirect
        </button>
      {:else if !activity && !focus}<p>Choose an editable text field or widget to get started.</p>
      {:else if !activity && focus}
        <div class="chips">
          {#each focus.hints as hint (hint)}<button onclick={() => run(hint)}>{hint}</button>{/each}
        </div>
        <textarea
          aria-label="Ask AI"
          bind:this={input}
          bind:value={request}
          placeholder={'Ask about ' + focus.label + '…'}></textarea>
        <footer>
          <small>⌘ / Ctrl + Enter</small>{#if jobs.length}<button onclick={() => run(request, true)}>
              Resume
            </button>{/if}<button class="primary" disabled={!request.trim()} onclick={() => run()}>
            Suggest →
          </button>
        </footer>
      {/if}
      {/if}
    </section>
  {/if}
</div>

<style>
  .aw {
    font: 14px/1.5 system-ui;
    color: var(--color-fg);
    text-align: left;
  }
  .dock,
  section {
    position: fixed;
    bottom: 22px;
    right: 24px;
    z-index: 55;
    background: var(--color-panel);
    border: 1px solid var(--color-line);
    box-shadow: 0 12px 44px #15102b26;
    border-radius: 20px;
    padding: 6px;
  }
  .widgetAgent .dock {
    bottom: 78px;
  }
  .dock,
  header,
  footer,
  .chips {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  section {
    width: min(374px, 94vw);
    max-height: 78dvh;
    overflow: auto;
    padding: 16px;
    display: grid;
    gap: 12px;
  }
  section.inline {
    bottom: auto;
    right: auto;
    max-height: 58dvh;
  }
  strong,
  footer small {
    margin-right: auto;
  }
  button {
    font-size: 13px;
    padding: 7px 11px;
    border-radius: 14px;
  }
  .primary {
    background: var(--color-accent);
    color: var(--color-on-accent);
  }
  .chips {
    flex-wrap: wrap;
  }
  .chips button {
    background: var(--color-page);
  }
  textarea,
  select {
    padding: 10px;
    width: 100%;
    border: 1px solid var(--color-line);
    border-radius: 12px;
  }
  article,
  .list {
    padding: 10px;
    background: var(--color-page);
    border-radius: 12px;
    overflow-wrap: anywhere;
  }
  .list {
    max-height: 126px;
    overflow: auto;
  }
  label {
    display: block;
  }
  p {
    white-space: pre-wrap;
    max-height: 130px;
    overflow: auto;
    margin: 6px 0;
  }
  small {
    color: var(--color-muted);
  }
  section[hidden]{display:none}
  .dock{border-radius:40px;padding:4px 4px 4px 8px}
  .orb{position:relative;display:grid;place-items:center;width:52px;height:52px;border-radius:50%;background:radial-gradient(circle at 28% 20%,#7ae3ff,#146eed 48%,#5735b9);color:white;font-size:26px;border:0;box-shadow:0 4px 15px #1263e64d}
  .orb b{position:absolute;right:-3px;top:-4px;border:2px solid var(--color-panel);border-radius:50%;min-width:21px;background:#ffd270;color:#342602;font-size:12px}
  .orb.working::before,.dock[data-phase=Listening] .orb::before{content:'';position:absolute;inset:-4px;border:3px solid #67baff;border-top-color:transparent;border-radius:50%}
  .dock[data-phase=Thinking] .orb{background:linear-gradient(145deg,#9b68ff,#195ce5)}
  .pointer{position:fixed;display:flex;align-items:center;z-index:53;padding:5px;gap:2px;background:var(--color-panel);border-radius:18px;box-shadow:0 4px 24px #00255740;border:1px solid var(--color-accent);max-width:96vw;flex-wrap:wrap}
  .pointer span{overflow:hidden;white-space:nowrap;text-overflow:ellipsis;max-width:165px;padding:0 8px}
  .pointer button{padding:6px;font-size:12px}
  .pointer.busy{background:var(--color-accent);color:var(--color-on-accent)}
  .pointer.busy button{color:var(--color-fg)}
  .thread p{margin:4px 0;overflow-wrap:anywhere}
  .thread p:first-of-type{padding:8px 12px;background:var(--color-page);border-radius:12px;text-align:right}
  @media(prefers-reduced-motion:no-preference){.pointer{transition:left .32s,top .32s}.orb.working span{animation:turn 2s linear infinite}}
  @media (prefers-reduced-motion: no-preference) {
    .working::before {
      animation: turn 1s linear infinite;
    }
  }
  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }
  .dock button:first-child {
    max-width: 145px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  :global([data-agent-state]) {
    outline: 2px solid var(--color-accent);
    outline-offset: 2px;
  }
  :global([data-agent-state='waiting']) {
    outline: 2px dashed #d99524;
  }
  @media (prefers-reduced-motion: no-preference) {
    .working,
    :global([data-agent-state='working']) {
      animation: pulse 1s infinite alternate;
    }
  }
  @keyframes pulse {
    to {
      box-shadow: 0 0 0 7px #867afa44;
    }
  }
</style>
