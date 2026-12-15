import {markcutRoot,configureTestHost} from './fixture.mjs';
import {test} from 'vitest';
import assert from 'node:assert/strict';
import {mkdtempSync, mkdirSync, writeFileSync, rmSync, utimesSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {execFileSync} from 'node:child_process';
import {versionPreviewMedia} from '../remote-assets.mjs';

test('immutable cache key tracks mounted preview source and works for past compiled revisions',()=>{
  const dir=mkdtempSync(join(tmpdir(),'markcut-proxy-version-'));
  try {
    mkdirSync(join(dir,'run'),{recursive:true});
    const file=join(dir,'run','film.mp4');
    writeFileSync(file,Buffer.from('first film'));
    const origin='https://preview.example.test';
    const url=origin+'/preview-files/vlog/run/film.mp4';
    const exported=join(dir,'exports','markcut');
    const generated=join(exported,'generated','1234567890abcdef');
    mkdirSync(generated,{recursive:true});
    const generatedVideo=join(generated,'clip.mp4');
    writeFileSync(generatedVideo,Buffer.from('generated film'));
    const generatedURL=origin+'/files/markcut/generated/1234567890abcdef/clip.mp4';
    const source={root:{children:[{type:'video',src:url}, {src:origin+'/files/vlog/run/film.mp4'},
      {src:'https://elsewhere.example.test/preview-files/vlog/run/film.mp4'},
      {type:'video',src:generatedURL}, {type:'audio',src:origin+'/files/markcut/generated/sound.m4a'},
      {markup:`<video src='${origin}/files/vlog/run/film.mp4' autoPlay />`},
      {src:origin+'/files/markcut/cache/preserved.mp4'}]}};
    const mounts={vlog:dir};
    const first=versionPreviewMedia(source,origin,mounts,exported);
    const found=first.root.children[0].src;
    assert.match(found,/\?pv=[a-f0-9]{16}$/);
    assert.equal(versionPreviewMedia(source,origin,mounts,exported).root.children[0].src,found);
    assert.equal(first.root.children[1].src,found,'older /files/ videos use the preview route');
    assert.equal(first.root.children[2].src,source.root.children[2].src);
    const exportedPreview=first.root.children[3].src;
    assert.match(exportedPreview,/\/preview-files\/markcut\/generated\/.+\?pv=[a-f0-9]{16}$/);
    assert.equal(first.root.children[4].src,source.root.children[4].src,'audio remains untouched');
    assert.match(first.root.children[5].markup,/\/preview-files\/vlog\/run\/film\.mp4\?pv=/,
      'legacy inline HTML video attributes use the same proxy');
    assert.equal(first.root.children[6].src,source.root.children[6].src,
      'other private export URLs do not get converted');
    assert.equal(source.root.children[0].src,url,'compiled source is not mutated');
    assert.equal(versionPreviewMedia(first,origin,mounts,exported).root.children[0].src,found,'idempotent');
    writeFileSync(file,Buffer.from('updated video longer than before'));
    const second=versionPreviewMedia(source,origin,mounts,exported).root.children[0].src;
    assert.notEqual(second,found,'a replaced video cannot reuse a stale CDN key');
    writeFileSync(generatedVideo,Buffer.from('new snapshot of generated video'));
    const newExported=versionPreviewMedia(source,origin,mounts,exported).root.children[3].src;
    assert.notEqual(newExported,exportedPreview,'generated snapshot changes must version URL too');
  } finally {rmSync(dir,{recursive:true,force:true});}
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
