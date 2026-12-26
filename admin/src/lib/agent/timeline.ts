export type RecordLine={label:string;request:string;result:string;state:string;time:number};
export function archive(storage:Storage,scope:string,lines?:RecordLine[]):RecordLine[]{
 const key='contentera.studio.activity.v1:'+scope;
 if(lines){
   if(!lines.length)storage.removeItem(key);
   else storage.setItem(key,JSON.stringify(lines.slice(0,50)));
   return [];
 }
 const data:unknown=JSON.parse(storage.getItem(key)??'[]');
 if(!Array.isArray(data))return [];
 return data.filter(x=>x&&typeof x.time==='number'&&[x.label,x.request,x.result,x.state].every(s=>typeof s==='string')).slice(0,50);
}
export function positions(){
 const widgets=document.querySelectorAll<HTMLElement>('[data-agent-widget]');
 return new Map(Array.from(widgets,n=>[n.dataset.agentWidget!,n.getBoundingClientRect()]));
}
export function animateChange(before:ReturnType<typeof positions>){
 if(matchMedia('(prefers-reduced-motion: reduce)').matches)return;
 for(const n of document.querySelectorAll<HTMLElement>('[data-agent-widget]')){
  const prev=before.get(n.dataset.agentWidget!),now=n.getBoundingClientRect();
  if(!now.width||!now.height)continue;
  if(!prev){n.animate([{opacity:0,scale:'0.95'},{opacity:1,scale:'1'}],{duration:280});continue}
  if(prev.top===now.top&&prev.left===now.left&&prev.width===now.width&&prev.height===now.height)continue;
  n.animate([{translate:(prev.left-now.left)+'px '+(prev.top-now.top)+'px',scale:prev.width/now.width+' '+prev.height/now.height,transformOrigin:'top left'},{translate:'0 0',scale:'1',transformOrigin:'top left'}],{duration:260,easing:'ease-out'});
 }
}
