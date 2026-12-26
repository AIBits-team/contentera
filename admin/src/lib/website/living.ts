import { locate, move, place, remove } from './grid';
import { section, type Block, type WebPage } from './site';
import type { Device } from './responsive';

export type Change = { key:string; value:string };
export const insert = 'Add text below\n';
export const structural = ['Move up','Move down','Remove widget'];
export const keyOf = (b:Block,i:number)=>b.nodeId??'legacy-'+i;
export function summary(b:Block,device:Device){
 return JSON.stringify({heading:b.heading,text:b.text,color:b.color,motions:b.motions,device,width:b.responsive?.[device]?.width});
}
export function partialCopy(before:string,chunk:string){
 const data=JSON.parse(before);
 let changed=false;
 for(const match of chunk.matchAll(/"(heading|text|color)"\s*:\s*"((?:[^"\\]|\\.)*)/g)){
  try{
   const text=JSON.parse('"'+match[2]+'"');
   if(match[1]==='color'&&!/^#[a-f0-9]{6}$/i.test(text))continue;
   data[match[1]]=text;changed=true;
  }catch{ /* wait for the rest of an escape sequence */ }
 }
 return changed?JSON.stringify(data):'';
}
export function externalCopy(before:string,p:Record<string,unknown>){
 const data=JSON.parse(before);
 switch(p.operation){
  case 'remove':return 'Remove widget';
  case 'up':return 'Move up';
  case 'down':return 'Move down';
  case 'insert':case 'edit':break;
  default:throw Error('Unknown proposal');
 }
 if(p.operation==='insert'){data.heading='New text';data.text='';delete data.motions}
 let count=0;
 for(const field of ['heading','text','color','width']){
  const v=p[field];
  if(v===undefined)continue;
  if(field==='width'?typeof v!=='number'||!Number.isInteger(v)||v<10||v>100:
   typeof v!=='string'||v.length>(field==='text'?4000:240)|| (field==='color'&&!/^#[0-9a-f]{6}$/i.test(v)))throw Error('Invalid widget change');
  data[field]=v;count++;
 }
 if(!count)throw Error('Empty proposal');
 return (p.operation==='insert'?insert:'')+JSON.stringify(data);
}
// Only mutate a disposable copy. Both the preview and commit use the same operation.
export function project(page:WebPage,{key,value}:Change){
 const at=page.blocks.findIndex((b,i)=>keyOf(b,i)===key);
 if(at<0)throw Error('Widget no longer exists.');
 if(value==='Remove widget'){
  if(page.blocks.length===1)throw Error('Keep at least one widget.');
  remove(page,at);return;
 }
 if(value==='Move up'||value==='Move down'){
  const dest=at+(value==='Move up'?-1:1);
  if(!page.blocks[dest])throw Error('Already at the edge of this page.');
  move(page,at,dest);return;
 }
 const adding=value.startsWith(insert);
 const {heading,text,color,motions,width,device}=JSON.parse(adding?value.slice(insert.length):value);
 if(typeof heading!=='string'||typeof text!=='string'||!/^#[0-9a-f]{6}$/i.test(color))throw Error('Check the proposed text and color.');
 const b:Block={...(adding?section('Text'):page.blocks[at]),heading,text,color,motions};
 if(width!=null){
  if(!Number.isInteger(width)||width<10||width>100||!['Desktop','Tablet','Phone'].includes(device))throw Error('Choose 10–100% width.');
  const d=device as Device;
  b.responsive={...b.responsive,[d]:{...b.responsive?.[d],width}};
 }
 if(adding)place(page,b,locate(page,at),at+1);else page.blocks[at]=b;
}
