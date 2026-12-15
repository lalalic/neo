import './fixture.mjs';
import {describe,it,expect} from 'vitest';
import {mkdtempSync,mkdirSync,writeFileSync,readFileSync,rmSync,existsSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {createHash} from 'node:crypto';
import {hostPublisher} from '../runtime.mjs';
import {getPreviewMedia} from '../preview.mjs';
import {
 browserPlayerUrl,publishBrowserPlayerPage,publishBrowserPlayerRevision,
 publishCompiledCache,EXPORT_ROOT,
} from '../remote-assets.mjs';

describe('File Server browser preview reuses Neo Mobile Markcut Player',()=>{
 it('publishes exactly one generic Player HTML and uses existing mounted video.md URLs',()=>{
  const dir=mkdtempSync(join(tmpdir(),'neo-markcut-browser-'));
  const source=join(dir,'video.md');writeFileSync(source,'# video\n');
  const hash=createHash('sha256').update(source).digest('hex');
  try{
   const url=publishBrowserPlayerPage(source);
   expect(url).toBe('https://publisher.example.test/files/markcut/player/browser.html?source='+hash);
   const html=readFileSync(join(EXPORT_ROOT,'player','browser.html'),'utf8');
   expect(html).toContain('id="remotion-root"');
   expect(html).toContain('window.__markcutRevision=revision');
   expect(html).toContain('https://publisher.example.test/files/markcut/player/');
   expect(html).toContain('https://publisher.example.test/files/markcut/revisions/'+'f'.repeat(64)+'.browser.json');
   expect(html).not.toContain(source);
   expect(publishBrowserPlayerPage(source)).toBe(url);
   expect(existsSync(join(EXPORT_ROOT,'revisions',hash+'.html'))).toBe(false);
   expect(existsSync(join(EXPORT_ROOT,'revisions',hash+'.browser.json'))).toBe(false);
   const mounted=()=> 'https://publisher.example.test/files/vlog/video.md';
   expect(browserPlayerUrl(source,'https://publisher.example.test',mounted)).toBe(mounted());
   expect(publishBrowserPlayerPage(source,{mount:mounted})).toBe(mounted());
   expect(()=>browserPlayerUrl('video.md')).toThrow(/absolute/);
  }finally{rmSync(dir,{recursive:true,force:true});}
 });
 it('ships normalized media using the same formatter as Neo Mobile, without changing original media URL',()=>{
  const dir=mkdtempSync(join(tmpdir(),'neo-markcut-proxy-'));
  const source=join(dir,'video.md'),mediaDir=join(dir,'run/input/media');
  mkdirSync(join(mediaDir,'.normalized'),{recursive:true});
  writeFileSync(source,'# video\n');
  writeFileSync(join(mediaDir,'001.mov'),'original video bytes');
  writeFileSync(join(mediaDir,'.normalized','001.mp4'),'smaller proxy bytes');
  writeFileSync(join(mediaDir,'metadata.json'),JSON.stringify({'001.mov':{normalized:'.normalized/001.mp4'}}));
  const hash=createHash('sha256').update(source).digest('hex');
  const contentHash='2'.repeat(64);
  const mounts=hostPublisher().mountsFile;
  writeFileSync(mounts,JSON.stringify({vlog:dir}));
  const original='https://publisher.example.test/files/vlog/run/input/media/001.mov';
  const snapshot={root:{type:'root',width:640,height:480,fps:30,durationInSeconds:2,
   children:[{type:'scene',durationInSeconds:2,children:[{type:'video',src:original}]}]}};
  try{
   publishCompiledCache(contentHash,snapshot);
   const mobileMedia=getPreviewMedia(contentHash);
   const result={contentHash,revisionId:contentHash,
    compiledUrl:'https://publisher.example.test/files/markcut/cache/'+contentHash+'.json'};
   publishBrowserPlayerRevision(source,result,mobileMedia);
   const payload=JSON.parse(readFileSync(join(EXPORT_ROOT,'revisions',hash+'.browser.json'),'utf8'));
   expect(payload.revisionId).toBe(contentHash);
   expect(payload.path).toBe('https://publisher.example.test/files/vlog/video.md');
   expect(payload.review).toEqual({readonly:true,delivery:'text'});
   expect(payload.compiled).toEqual(mobileMedia.compiled);
   const media=payload.compiled.root.children[0].children[0];
   expect(media.src).toBe(original);
   expect(media.normalized).toMatch(/^https:\/\/publisher\.example\.test\/files\/markcut\/generated\/2{64}\/preview-[a-f0-9]{64}\.mp4$/);
   expect(readFileSync(join(EXPORT_ROOT,'generated',contentHash,media.normalized.split('/').at(-1)),'utf8')).toBe('smaller proxy bytes');
   expect(snapshot.root.children[0].children[0].src).toBe(original);
   expect(readFileSync(source,'utf8')).toBe('# video\n');
  }finally{
   rmSync(dir,{recursive:true,force:true});
   rmSync(join(EXPORT_ROOT,'cache',contentHash+'.json'),{force:true});
   rmSync(join(EXPORT_ROOT,'revisions',hash+'.browser.json'),{force:true});
   rmSync(join(EXPORT_ROOT,'generated',contentHash),{recursive:true,force:true});
   rmSync(mounts,{force:true});
  }
 });
});
