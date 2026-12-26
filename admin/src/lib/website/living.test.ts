import { it,expect } from 'vitest';
import { editableSite,starter,parseSite } from './site';
import {project,externalCopy,partialCopy,summary} from './living';

it('streams only text and colors and retains untouched content',()=>{
 const before=summary(starter().pages[0].blocks[0],'Phone');
 const next=JSON.parse(partialCopy(before,'{"heading":"Kyoto","text":"Rivers and'));
 expect(next.heading).toBe('Kyoto');
 expect(next.text).toBe('Rivers and');
 expect(next.color).toBe(JSON.parse(before).color);
 expect(partialCopy(before,'{"color":"#xyz","kind":"Code"}')).toBe('');
});
it('applies structured changes to a copy with stable identity and device-specific widths',()=>{
 const original=editableSite(starter()),draft=parseSite(original),page=draft.pages[0],b=page.blocks[0];
 const key=b.nodeId!,before=summary(b,'Phone');
 project(page,{key,value:externalCopy(before,{operation:'edit',heading:'Kyoto',width:63})});
 expect(page.blocks[0].responsive?.Phone?.width).toBe(63);
 expect(original.pages[0].blocks[0].heading).not.toBe('Kyoto');
 project(page,{key,value:'Move down'});
 expect(page.blocks[1].nodeId).toBe(key);
 project(page,{key,value:externalCopy(before,{operation:'insert',text:'Visit'})});
 expect(page.blocks[2].text).toBe('Visit');
 project(page,{key,value:'Remove widget'});
 expect(()=>parseSite(draft)).not.toThrow();
 expect(()=>project(page,{key,value:'Remove widget'})).toThrow();
});
it('rejects unsupported operations and out-of-range proposals',()=>{
 const before=summary(starter().pages[0].blocks[0],'Desktop');
 for(const patch of [{operation:'save'},{operation:'edit',width:101},{operation:'edit',color:'red'},{operation:'edit',text:{}}]){
   expect(()=>externalCopy(before,patch)).toThrow();
 }
});
