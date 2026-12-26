<script lang="ts">
 import {onDestroy} from 'svelte';
 import {sessionFetch} from '../api/events';
 let {visible,widgets,receive,status}:{
  visible:boolean;widgets:()=>{key:string;label:string}[];
  receive:(p:Record<string,unknown>,id:number)=>string;status:()=>string
 }=$props();
 let code=$state(''),notice=$state(''),busy=$state(false);
 let timer:ReturnType<typeof setTimeout>,closed=false;
 async function exchange(room:string,action:string,payload?:unknown){
  const res=await sessionFetch('/agent/studio/live',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({room,action,payload}),signal:AbortSignal.timeout(8000)});
  if(!res.ok)throw Error('Pairing unavailable.');
  return res.json();
 }
 function disconnect(){
  clearTimeout(timer);
  if(code)void exchange(code,'close').catch(()=>{});
  code='';notice='';
 }
 async function pair(){
  if(busy)return;
  busy=true;
  const room=crypto.randomUUID();
  let ack=0,last='';
  async function poll(){
    try{
      const response=await exchange(room,'poll',{ack,widgets:widgets(),status:{last,review:status()}});
      if(code!==room)return;
      for(const event of response.events){
        if(event.id<=ack)continue;
        try{last=receive(event.proposal,event.id)}catch{last='Rejected invalid proposal'}
        ack=event.id;
      }
      timer=setTimeout(poll,1200);
    }catch{if(code===room){disconnect();notice='Pairing ended. Connect again to continue.'}}
  }
  try{
   await exchange(room,'open',widgets());
   if(closed)return;
   code=room;notice='';void poll();
  }catch{notice='Could not pair. Check your Studio session.'}
  finally{busy=false}
 }
 onDestroy(()=>{closed=true;disconnect()});
</script>
{#if visible}
 <details open={!!code}>
   <summary>{code?'MCP paired':'Connect an external agent'}</summary>
   {#if code}
    <p>Share this code privately with the same account in Codex, Claude Code or Gemini. Expires in 15 minutes.</p>
    <code data-testid="pair-code">{code}</code>
    <button onclick={disconnect}>Disconnect</button>
   {:else}
    <p>Share widget names on this page for 15 minutes. Each proposal needs your approval.</p>
    <button disabled={busy} onclick={pair}>Pair MCP</button>
   {/if}
   <small role="status">{notice}</small>
 </details>
{/if}
<style>
 details{font-size:13px;background:var(--color-page);padding:10px;border-radius:12px}
 summary{cursor:pointer}
 code{display:block;overflow-wrap:anywhere;margin:8px 0;user-select:all}
</style>
