import {markcutRoot,configureTestHost} from './fixture.mjs';
import {describe,it,expect} from 'vitest';
import {mkdtemp,readFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
import {webcrypto,createHash} from 'node:crypto';
import {publishPreviewRevision,publishPreviewOperation} from '../remote-assets.mjs';
import {previewPageUrl,publishPreviewPage,legacyPreviewRedirect} from '../preview-page.mjs';
import {buildPreviewBridgeScript} from '../bridge.mjs';

const hash='a'.repeat(64);
const digest='b'.repeat(64);

describe('Unified native/hosted Markcut Preview page',()=>{
 it('uses one source-indexed Preview URL for both mounted and unmounted Markdown',()=>{
  const origin='https://publisher.example.test';
  const file='/private/webhelm/demo.md';
  const url=previewPageUrl(file,origin);
  const key=createHash('sha256').update(file).digest('hex');
  expect(url).toBe(origin+'/files/markcut/preview.html?source='+key);
  expect(url).not.toContain(file);
  expect(()=>previewPageUrl('relative.md',origin)).toThrow();
  expect(()=>previewPageUrl('/tmp/video.json',origin)).toThrow();
  expect(legacyPreviewRedirect()).toContain('/files/markcut/preview.html?source=');
  expect(legacyPreviewRedirect()).not.toContain('markcut:revision');
 });
 it('redirects historical design URLs without loading a second player',async()=>{
  const html=legacyPreviewRedirect();
  const match=html.match(/<script>([\s\S]*?)<\/script>/);
  expect(match).not.toBeNull();
  const script=new vm.Script(match![1]);
  async function verify(query:string,expected:string){
    let redirected='';
    const document:any={body:{textContent:''}};
    const location={search:query,replace:(url:string)=>{redirected=url;}};
    const ctx=vm.createContext({URLSearchParams,TextEncoder,crypto:webcrypto,location,document});
    script.runInContext(ctx);
    for(let n=0;n<12 && !redirected && !document.body.textContent;n++)await new Promise(r=>setTimeout(r,5));
    expect(redirected).toBe(expected);
    expect(document.body.textContent).toBe('');
  }
  const p='/files/vlog/demo.md',id=createHash('sha256').update(p).digest('hex');
  await verify('?path='+encodeURIComponent(p),'/files/markcut/preview.html?source='+id);
  await verify('?source='+hash,'/files/markcut/preview.html?source='+hash);
  const badDocument:any={body:{textContent:''}},badLocation={search:'?path='+encodeURIComponent('/files/markcut/cache/unsafe.md'),replace:()=>{throw Error('unsafe redirect')}};
  script.runInContext(vm.createContext({URLSearchParams,TextEncoder,crypto:webcrypto,location:badLocation,document:badDocument}));
  for(let n=0;n<12 && !badDocument.body.textContent;n++)await new Promise(r=>setTimeout(r,5));
  expect(badDocument.body.textContent).toContain('Invalid legacy Preview path');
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
   publishPreviewOperation(caller,operationId,{root,origin:'https://publisher.example.test',mount:()=> 'https://publisher.example.test'+canonical});
   expect(JSON.parse(await readFile(join(root,'preview-operations',key(canonical)+'.json'),'utf8'))).toEqual({requestedPath:canonical,operationId});
   expect(JSON.parse(await readFile(join(root,'preview-operations',key(caller)+'.json'),'utf8'))).toEqual({requestedPath:caller,operationId});
   expect(JSON.parse(await readFile(join(root,'revisions',key(canonical)+'.json'),'utf8'))).toEqual(mounted);
  }finally{await rm(root,{recursive:true,force:true});}
 });
 it('publishes the same canonical Preview from a mounted HTTPS caller',async()=>{
  const root=await mkdtemp(join(tmpdir(),'markcut-mounted-caller-preview-'));
  const origin='https://publisher.example.test';
  const local='/private/project/demo.md';
  const mounted='/files/demo/demo.md';
  const caller=origin+mounted;
  const value={path:local,requestedPath:caller,contentHash:hash,compiledUrl:origin+'/files/markcut/cache/'+hash+'.json'};
  const key=x=>createHash('sha256').update(x).digest('hex');
  try{
   publishPreviewRevision(caller,value,{root,origin,mount:()=>origin+mounted});
   const entry=JSON.parse(await readFile(join(root,'revisions',key(local)+'.json'),'utf8'));
   expect(entry).toMatchObject({requestedPath:local,path:local,contentHash:hash});
   const hosted=JSON.parse(await readFile(join(root,'revisions',key(mounted)+'.json'),'utf8'));
   expect(hosted).toMatchObject({requestedPath:mounted,contentHash:hash});
   const byCaller=JSON.parse(await readFile(join(root,'revisions',key(caller)+'.json'),'utf8'));
   expect(byCaller.requestedPath).toBe(caller);
   expect(previewPageUrl(local,origin)).toContain('source='+key(local));
  }finally{await rm(root,{recursive:true,force:true});}
 });
 it('keeps a published unmounted source in the readonly revision and operation indexes',async()=>{
  const root=await mkdtemp(join(tmpdir(),'markcut-unmounted-design-'));
  const source='/private/capture/webhelm-video.md',origin='https://publisher.example.test';
  const key=createHash('sha256').update(source).digest('hex');
  try{
   const url=previewPageUrl(source,origin);
   expect(new URL(url).searchParams.get('source')).toBe(key);
   publishPreviewRevision(source,{requestedPath:source,path:source,contentHash:hash,
    compiledUrl:origin+'/files/markcut/cache/'+hash+'.json'}, {root,origin,mount:()=>null});
   publishPreviewOperation(source,'12345678-1234-1234-1234-123456789abc',{root,origin,mount:()=>null});
   expect(JSON.parse(await readFile(join(root,'preview-operations',key+'.json'),'utf8'))).toEqual({requestedPath:source,operationId:'12345678-1234-1234-1234-123456789abc'});
   expect(JSON.parse(await readFile(join(root,'revisions',key+'.json'),'utf8')).contentHash).toBe(hash);
  }finally{await rm(root,{recursive:true,force:true});}
 });
 it('publishes the same Preview page and only a backwards-compatible redirect',async()=>{
  const root=await mkdtemp(join(tmpdir(),'markcut-design-ui-'));
  try{
   const html='<!doctype html><html><body>Markcut existing player</body></html>';
   const file=publishPreviewPage({root,html});
   expect(file).toBe(join(root,'preview.html'));
   expect(await readFile(file,'utf8')).toBe(html);
   expect((await readFile(join(root,'design.html'),'utf8'))).toContain("location.replace('/files/markcut/preview.html?source='");
   expect(publishPreviewPage({root,html})).toBe(file);
  }finally{await rm(root,{force:true,recursive:true});}
 });
 it('uses the existing preview provider and does not couple Markcut CLI to browser lifecycle',()=>{
  const server=readFileSync(new URL('../server.mjs',import.meta.url),'utf8');
  const cli=readFileSync(join(markcutRoot,'bin/markcut'),'utf8');
  const viewer=readFileSync(new URL('../preview-page.mjs',import.meta.url),'utf8');
  expect(server).toContain('previewUrl=previewPageUrl(operation.path)');
  expect(server).toContain('publishPreviewPage();');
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
   if(url.includes('/preview-operations/'))return {ok:true,json:async()=>({requestedPath:path,operationId})};
   if(url.includes('/operations/'))return {ok:true,json:async()=>({id:operationId,state:operationState,stage:'publishing-static-preview',error:'Bad duration',result:{contentHash:current}})};
   if(url.includes('/revisions/'))return {ok:true,json:async()=>({requestedPath:path,revisionId:current,contentHash:current,
    compiledUrl:'https://publisher.example.test/files/markcut/cache/'+current+'.json'})};
   if(url.includes('/cache/'))return {ok:true,json:async()=>({width:640,height:360,fps:30,children:[]})};
   throw Error('Unexpected URL '+url);
  };
  const context=vm.createContext({window,document,location:{pathname:'/files/markcut/preview.html',search:'?source='+createHash('sha256').update(path).digest('hex')},
   fetch,crypto:webcrypto,TextEncoder,URL,URLSearchParams,setTimeout,clearTimeout,CustomEvent:class {type:string;detail:any;
    constructor(type:string,options:any){this.type=type;this.detail=options.detail;}}});
  vm.runInContext(buildPreviewBridgeScript().replaceAll('__MARKCUT_ORIGIN__',JSON.stringify('https://publisher.example.test')),context);
  await new Promise(done=>setTimeout(done,50));
  expect(window.__markcutRevision?.contentHash).toBe(hash);
  expect(window.__markcutHostedPreview).toBe(true);
  expect(window.__markcutDesignMode).toBeUndefined();
  expect(dispatched.some(x=>x.method==='ui/initialize'||x.method==='ui/message')).toBe(false);
  operationState='failed';await poll();await new Promise(done=>setTimeout(done,50));
  expect(elements.get('preview-compile-status')?.textContent).toBe('Compilation failed: Bad duration · Previous preview shown');
  expect(window.__markcutRevision?.contentHash).toBe(hash);
  operationState='compiling';await poll();
  expect(elements.get('preview-compile-status')?.textContent).toContain('Compiling latest version');
  operationState='ready';
  current=digest;await poll();await new Promise(done=>setTimeout(done,50));
  expect(window.__markcutRevision?.contentHash).toBe(digest);
  expect(elements.get('preview-compile-status')?.textContent).toBe('');
  expect(dispatched.some(x=>x.method==='ui/message')).toBe(false);
 });
});
