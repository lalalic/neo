import {markcutRoot,configureTestHost} from './fixture.mjs';
import {describe,it,expect} from 'vitest';
import {mkdtemp,readFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
import {webcrypto,createHash} from 'node:crypto';
import {publishPreviewRevision,publishDesignOperation} from '../remote-assets.mjs';
import {designViewerUrl,publishDesignViewer} from '../design-viewer.mjs';
import {buildPreviewBridgeScript} from '../bridge.mjs';

const hash='a'.repeat(64);
const digest='b'.repeat(64);

describe('NeoY standalone Markcut design mode',()=>{
 it('returns a mounted viewer URL or an opaque published preview identity',()=>{
  const origin='https://publisher.example.test';
  const file='/mounted/vlog/video.md';
  const url=designViewerUrl(file,origin,()=>origin+'/files/vlog/video.md');
  expect(new URL(url!).searchParams.get('path')).toBe('/files/vlog/video.md');
  expect(url).not.toMatch(/session|revision|review/);
  const unmounted=designViewerUrl(file,origin,()=>null);
  expect(new URL(unmounted!).searchParams.get('source')).toBe(createHash('sha256').update(file).digest('hex'));
  expect(unmounted).not.toContain(file);
  expect(new URL(unmounted!).searchParams.has('path')).toBe(false);
  expect(()=>designViewerUrl('relative.md',origin,()=>null)).toThrow();
  expect(()=>designViewerUrl(file,origin,()=>origin+'/files/markcut/cache/evil.md')).toThrow();
  expect(()=>designViewerUrl(file,origin,()=>origin+'/files/vlog/../secret.md')).toThrow();
 });
 it('publishes the same revision by both caller path and canonical mounted video.md identity',async()=>{
  const root=await mkdtemp(join(tmpdir(),'markcut-design-revisions-'));
  const caller='/home/source/video.md',canonical='/files/vlog/video.md';
  const payload={requestedPath:caller,path:caller,contentHash:hash,compiledUrl:'https://publisher.example.test/files/markcut/cache/'+hash+'.json'};
  const key=value=>createHash('sha256').update(value).digest('hex');
  try {
   const url=publishPreviewRevision(caller,payload,{root,origin:'https://publisher.example.test',
     mount:()=> 'https://publisher.example.test'+canonical});
   expect(url).toContain('/revisions/'+key(caller)+'.json');
   const local=JSON.parse(await readFile(join(root,'revisions',key(caller)+'.json'),'utf8'));
   const mounted=JSON.parse(await readFile(join(root,'revisions',key(canonical)+'.json'),'utf8'));
   expect(local.requestedPath).toBe(caller);
   expect(mounted.requestedPath).toBe(canonical);
   expect(mounted.compiledUrl).toBe(local.compiledUrl);
   const operationId='12345678-1234-1234-1234-123456789abc';
   publishDesignOperation(caller,operationId,{root,origin:'https://publisher.example.test',mount:()=> 'https://publisher.example.test'+canonical});
   expect(JSON.parse(await readFile(join(root,'design-operations',key(canonical)+'.json'),'utf8'))).toEqual({requestedPath:canonical,operationId});
   expect(JSON.parse(await readFile(join(root,'design-operations',key(caller)+'.json'),'utf8'))).toEqual({requestedPath:caller,operationId});
   expect(JSON.parse(await readFile(join(root,'revisions',key(canonical)+'.json'),'utf8'))).toEqual(mounted);
  }finally{await rm(root,{recursive:true,force:true});}
 });
 it('keeps a published unmounted source in the readonly revision and operation indexes',async()=>{
  const root=await mkdtemp(join(tmpdir(),'markcut-unmounted-design-'));
  const source='/private/capture/webhelm-video.md',origin='https://publisher.example.test';
  const key=createHash('sha256').update(source).digest('hex');
  try{
   const url=designViewerUrl(source,origin,()=>null);
   expect(new URL(url!).searchParams.get('source')).toBe(key);
   publishPreviewRevision(source,{requestedPath:source,path:source,contentHash:hash,
    compiledUrl:origin+'/files/markcut/cache/'+hash+'.json'}, {root,origin,mount:()=>null});
   publishDesignOperation(source,'12345678-1234-1234-1234-123456789abc',{root,origin,mount:()=>null});
   expect(JSON.parse(await readFile(join(root,'design-operations',key+'.json'),'utf8'))).toEqual({requestedPath:source,operationId:'12345678-1234-1234-1234-123456789abc'});
   expect(JSON.parse(await readFile(join(root,'revisions',key+'.json'),'utf8')).contentHash).toBe(hash);
  }finally{await rm(root,{recursive:true,force:true});}
 });
 it('publishes the same player without creating a second viewer',async()=>{
  const root=await mkdtemp(join(tmpdir(),'markcut-design-ui-'));
  try{
   const html='<!doctype html><html><body>Markcut existing player</body></html>';
   const file=publishDesignViewer({root,html});
   expect(await readFile(file,'utf8')).toBe(html);
   expect(publishDesignViewer({root,html})).toBe(file);
  }finally{await rm(root,{force:true,recursive:true});}
 });
 it('uses the existing preview provider and does not couple Markcut CLI to browser lifecycle',()=>{
  const server=readFileSync(new URL('../server.mjs',import.meta.url),'utf8');
  const cli=readFileSync(join(markcutRoot,'bin/markcut'),'utf8');
  const viewer=readFileSync(new URL('../design-viewer.mjs',import.meta.url),'utf8');
  expect(server).toContain('designUrl=designViewerUrl(operation.path)');
  expect(server).toContain('if(designUrl)publishDesignViewer();');
  expect(server).toContain('readonly');
  expect(cli).not.toContain('--design');
  expect(viewer).not.toContain('webhelm');
  expect(viewer).not.toContain('spawn(');
  expect(viewer).not.toContain('SIGINT');
 });
 it.each(['mounted','published'])('loads and refreshes %s Preview without MCP host or review messages',async(mode)=>{
  const path=mode==='mounted'?'/files/vlog/video.md':'/private/webhelm/video.md';
  let current=hash;
  const operationId='12345678-1234-1234-1234-123456789abc';
  let operationState='ready';
  let poll:()=>unknown=()=>{};
  const dispatched:any[]=[];
  const node=()=>({value:'',hidden:false,disabled:false,textContent:'',style:{display:''},onclick:null,
    addEventListener(){},replaceChildren(){}});
  const elements=new Map<string,ReturnType<typeof node>>();
  const document={body:{classList:{add:()=>{}}},querySelector:()=>node(),getElementById:(id:string)=>{
    if(!elements.has(id))elements.set(id,node());return elements.get(id)!;
  }};
  const window:any={
   parent:{postMessage:(m:any)=>dispatched.push(m)},
   addEventListener(){},dispatchEvent:(event:any)=>{dispatched.push(event);},
   setInterval:(callback:()=>unknown)=>{poll=callback;return 1;},
  };
  const fetch=async (url:string)=>{
   if(url.includes('/design-operations/'))return {ok:true,json:async()=>({requestedPath:path,operationId})};
   if(url.includes('/operations/'))return {ok:true,json:async()=>({id:operationId,state:operationState,stage:'publishing-static-preview',error:'Bad duration',result:{contentHash:current}})};
   if(url.includes('/revisions/'))return {ok:true,json:async()=>({requestedPath:path,revisionId:current,contentHash:current,
    compiledUrl:'https://publisher.example.test/files/markcut/cache/'+current+'.json'})};
   if(url.includes('/cache/'))return {ok:true,json:async()=>({width:640,height:360,fps:30,children:[]})};
   throw Error('Unexpected URL '+url);
  };
  const context=vm.createContext({window,document,location:{pathname:'/files/markcut/design.html',search:mode==='mounted'?'?path='+encodeURIComponent(path):'?source='+createHash('sha256').update(path).digest('hex')},
   fetch,crypto:webcrypto,TextEncoder,URL,URLSearchParams,setTimeout,clearTimeout,CustomEvent:class {type:string;detail:any;
    constructor(type:string,options:any){this.type=type;this.detail=options.detail;}}});
  vm.runInContext(buildPreviewBridgeScript().replaceAll('__MARKCUT_ORIGIN__',JSON.stringify('https://publisher.example.test')),context);
  await new Promise(done=>setTimeout(done,50));
  expect(window.__markcutRevision?.contentHash).toBe(hash);
  expect(window.__markcutDesignMode).toBe(true);
  expect(dispatched.some(x=>x.method==='ui/initialize'||x.method==='ui/message')).toBe(false);
  operationState='failed';await poll();await new Promise(done=>setTimeout(done,50));
  expect(elements.get('design-compile-status')?.textContent).toBe('Compilation failed: Bad duration · Previous preview shown');
  expect(window.__markcutRevision?.contentHash).toBe(hash);
  operationState='compiling';await poll();
  expect(elements.get('design-compile-status')?.textContent).toContain('Compiling latest version');
  operationState='ready';
  current=digest;await poll();await new Promise(done=>setTimeout(done,50));
  expect(window.__markcutRevision?.contentHash).toBe(digest);
  expect(elements.get('design-compile-status')?.textContent).toBe('');
  expect(dispatched.some(x=>x.method==='ui/message')).toBe(false);
 });
});
