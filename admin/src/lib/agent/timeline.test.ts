// @vitest-environment jsdom
import {it,expect} from 'vitest';
import {archive} from './timeline';
it('keeps bounded history per account, site and page and allows clearing it',()=>{
 const lines=Array.from({length:60},(_,time)=>({label:'Hero',state:'Applied',request:'Shorten',result:'New text',time}));
 archive(window.localStorage,'owner/site/home',lines);
 expect(archive(window.localStorage,'owner/site/home')).toEqual(lines.slice(0,50));
 expect(archive(window.localStorage,'other/site/home')).toEqual([]);
 archive(window.localStorage,'owner/site/home',[]);
 expect(archive(window.localStorage,'owner/site/home')).toEqual([]);
});
