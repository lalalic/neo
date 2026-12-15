import {markcutRoot,configureTestHost} from './fixture.mjs';
import {test} from 'vitest';
import assert from 'node:assert/strict';
import {mkdtempSync, mkdirSync, writeFileSync, rmSync, utimesSync,readFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {execFileSync} from 'node:child_process';
import {versionPreviewMedia} from '../remote-assets.mjs';

test('Markcut Vision selects explicit normalized streams without rewriting original src',()=>{
 const dir=mkdtempSync(join(tmpdir(),'markcut-stream-version-'));
 try {
  const folder=join(dir,'run/input/media');
  mkdirSync(join(folder,'.normalized'),{recursive:true});
  writeFileSync(join(folder,'film.mp4'),'large original');
  const proxy=join(folder,'.normalized','film-low.mp4');
  writeFileSync(proxy,'small normalized');
  writeFileSync(join(folder,'metadata.json'),JSON.stringify({'film.mp4':{normalized:'.normalized/film-low.mp4'}}));
  const origin='https://preview.example.test';
  const raw=origin+'/files/vlog/run/input/media/film.mp4';
  const old=origin+'/preview-files/vlog/run/input/media/film.mp4?pv=1234567890abcdef';
  const source={root:{children:[
    {type:'video',src:old},
    {type:'video',src:raw},
    {type:'image',src:'https://elsewhere.example.test/files/vlog/image.jpg'},
    {type:'audio',src:origin+'/files/markcut/generated/sound.m4a'},
    {type:'component',jsx:'<video src="'+raw+'" />'},
  ]}};
  const first=versionPreviewMedia(source,origin,{vlog:dir},dir,"a".repeat(64));
  const normalized=first.root.children[0].normalized;
  assert.equal(first.root.children[0].src,raw,'legacy preview URL becomes original src');
  assert.equal(first.root.children[1].src,raw);
  assert.match(normalized,/\/files\/markcut\/generated\/a{64}\/preview-[a-f0-9]{64}\.mp4$/);
  assert.equal(first.root.children[1].normalized,normalized);
  assert.equal(readFileSync(join(dir,"generated","a".repeat(64),normalized.split("/").at(-1)),"utf8"),"small normalized");
  const stale={root:{type:"video",src:raw,normalized:origin+"/files/vlog/run/input/media/.normalized/old.mp4?pv=abc"}};
  assert.equal(versionPreviewMedia(stale,origin,{vlog:dir},dir,"a".repeat(64)).root.normalized,normalized);
  assert.equal(first.root.children[2].src,source.root.children[2].src);
  assert.equal(first.root.children[3].normalized,undefined);
  assert.equal(first.root.children[4].jsx,source.root.children[4].jsx);
  assert.deepEqual(versionPreviewMedia(first,origin,{vlog:dir},dir,"a".repeat(64)),first,'idempotent');
  assert.equal(source.root.children[0].src,old,'source tree remains immutable');
  writeFileSync(proxy,'updated small normalized asset with new size');
  const second=versionPreviewMedia(source,origin,{vlog:dir},dir,"a".repeat(64));
  assert.notEqual(second.root.children[0].normalized,normalized,'new proxy revision busts cache');
  rmSync(join(folder,"metadata.json"));
  assert.equal(versionPreviewMedia(stale,origin,{vlog:dir},dir,"a".repeat(64)).root.normalized,undefined);
  assert.equal(readFileSync(join(dir,"generated","a".repeat(64),normalized.split("/").at(-1)),"utf8"),"small normalized","published bytes no longer need metadata");

 }finally{rmSync(dir,{recursive:true,force:true});}
});

test('immutable compiled revisions publish a new transport variant instead of overwriting an old player cache',()=>{
  const dir=mkdtempSync(join(tmpdir(),'markcut-transport-variant-'));
  try{
    const moduleURL=new URL('../remote-assets.mjs',import.meta.url).href;
    const runtimeURL=new URL('../runtime.mjs',import.meta.url).href;
    const script=`
      import {initializeHost} from ${JSON.stringify(runtimeURL)};
      await initializeHost(${JSON.stringify(markcutRoot)},{origin:'https://preview.example.test',exportRoot:${JSON.stringify(dir)},mountsFile:null,rewrites:{}});
      import {publishCompiledCache, prunePublishedCache} from ${JSON.stringify(moduleURL)};
      import {readFileSync,existsSync} from 'node:fs';
      import {join} from 'node:path';
      const hash='a'.repeat(64);
      const old={root:{children:[{src:'https://preview.example.test/files/demo/video.mp4'}]}};
      const next={root:{children:[{src:'https://preview.example.test/preview-files/demo/video.mp4?pv=1234567890abcdef'}]}};
      const original=publishCompiledCache(hash,old,'https://preview.example.test');
      const updated=publishCompiledCache(hash,next,'https://preview.example.test');
      if(original===updated || !updated.includes('-'))throw new Error('no distinct immutable variant');
      if(!updated.match(/-[a-f0-9]{16}\.json$/))throw new Error('variant URL missing suffix');
      if(publishCompiledCache(hash,next,'https://preview.example.test')!==updated)throw new Error('not idempotent');
      if(!readFileSync(join(${JSON.stringify(dir)},'cache',hash+'.json'),'utf8').includes('/files/demo/'))throw new Error('original overwritten');
      await prunePublishedCache(hash);
      if(existsSync(join(${JSON.stringify(dir)},'cache',hash+'.json')))throw new Error('canonical not pruned');
      if(existsSync(join(${JSON.stringify(dir)},'cache',updated.split('/').pop())))throw new Error('variant not pruned');
      console.log('TRANSPORT_VARIANTS_PASS');
    `;
    const result=execFileSync(process.execPath,['--input-type=module','-e',script],
      {encoding:'utf8',env:process.env});
    assert.match(result,/TRANSPORT_VARIANTS_PASS/);
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('publisher supplied URL migrations repair historical assets without touching other origins',async()=>{
 const origin='https://publisher.example.test';
 const old='https://retired.example.test';
 const rules={ [old+'/files/legacy/']:origin+'/files/markcut/', [old+'/preview-files/legacy/']:origin+'/preview-files/markcut/', [old+'/files/demo/']:origin+'/files/demo/' };
 await configureTestHost(undefined,rules);
 try{
  const src={root:{children:[{type:'audio',src:old+'/files/legacy/generated/a.wav'},{type:'component',jsx:"<img src='"+old+"/files/demo/image.png' />"},{src:old+'/files/unrelated/a.mp4'},{src:'https://other.example/files/demo/a.mp4'},{type:'alpha',src:old+'/files/legacy/generated/mask.png'}]}};
  const result=versionPreviewMedia(src,origin,{demo:'/tmp'});
  const c=result.root.children;
  assert.equal(c[0].src,origin+'/files/markcut/generated/a.wav');
  assert.equal(c[1].jsx,"<img src='"+origin+"/files/demo/image.png' />");
  assert.deepEqual(c.slice(2,4),src.root.children.slice(2,4));
  assert.equal(c[4].src,origin+'/files/markcut/generated/mask.png');
  assert.deepEqual(versionPreviewMedia(result,origin,{demo:'/tmp'}),result);
 }finally{await configureTestHost();}
});
