import {markcutRoot,configureTestHost} from './fixture.mjs';
import {describe,it,expect} from 'vitest';
import {mkdtemp,writeFile,readFile,readdir,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

describe('stateless Markcut MCP cache',()=>{
 it('reuses identical sources, preserves latest and retains ten previews without player processes',async()=>{
  const run=await mkdtemp(join(tmpdir(),'markcut-static-'));
  await configureTestHost(run);
  try{
   const {ensureVideoPreview}=await import('../preview.mjs');
   const input=join(run,'video.md');
   await writeFile(join(run,'photo.png'),Buffer.from('initial-media-bytes'));
   const versions=[];
   for(let i=0;i<11;i++){
    await writeFile(input,'# video\\nwidth:640 height:480 fps:30 layout:series\\n## Intro\\n- image src:photo.png duration:1 name:"Version '+i+'"\\n');
    const stages:string[]=[];
    const result=await ensureVideoPreview(input,{onProgress:(stage:string)=>stages.push(stage)});
    if(i===0)expect(stages).toEqual([
     'checking-cache','parsing-markdown','resolving-assets-and-generating-media',
     'compiling-scenes','writing-compiled-scenes','freezing-preview-assets','publishing-static-preview'
    ]);
    versions.push(result);
    expect(result.compiledUrl).toContain('/files/markcut/cache/'+result.contentHash+'.json');
    expect(JSON.parse(await readFile(join(run,'.markcut/local-preview/video/default/compiled.json'),'utf8'))).toBeTruthy();
   }
   expect((await readFile(input,'utf8'))).not.toContain('seed:');
   const again=await ensureVideoPreview(input);
   expect(again.contentHash).toBe(versions[10].contentHash);
   const cache=await readdir(join(run,'.markcut/local-preview/cache'));
   expect(cache.filter(x=>/^[a-f0-9]{64}[.]json$/.test(x))).toHaveLength(10);
   expect(cache).not.toContain(versions[0].contentHash+'.json');
   expect(cache).toContain(versions[1].contentHash+'.json');
   const published=await readdir(join(run,'exports','cache'));
   expect(published).toHaveLength(10);
   expect(JSON.parse(await readFile(join(run,'.markcut/local-preview/video/default/cache-index.json'),'utf8')).latest).toBe(versions[10].contentHash);
   expect(JSON.parse(await readFile(join(run,'exports','cache',versions[1].contentHash+'.json'),'utf8'))).toBeTruthy();
   const other=join(run,'other.md');
   await writeFile(other,'# video\nwidth:640 height:480 fps:30 layout:series\n## Other\n- image src:photo.png duration:1\n');
   const second=await ensureVideoPreview(other);
   expect(second.contentHash).not.toBe(again.contentHash);
   expect((await readdir(join(run,'.markcut/local-preview/cache'))).filter(x=>/^[a-f0-9]{64}[.]json$/.test(x))).toHaveLength(11);
   expect(JSON.parse(await readFile(join(run,'.markcut/local-preview/other/default/cache-index.json'),'utf8')).latest).toBe(second.contentHash);
   const previousLatest=await readFile(join(run,'.markcut/local-preview/video/default/compiled.json'),'utf8');
   await writeFile(input,'# video\naudio: ../outside.wav\n');
   await expect(ensureVideoPreview(input)).rejects.toThrow(/audio must/);
   expect(await readFile(join(run,'.markcut/local-preview/video/default/compiled.json'),'utf8')).toBe(previousLatest);
   // Local source assets are published as immutable files, not live paths.
   const media=join(run,'media.md'), photo=join(run,'photo2.png');
   await writeFile(photo,Buffer.from('small-image-payload'));
   await writeFile(media,'# video\nwidth:640 height:480 fps:30 layout:series\n## Photo\n- image src:photo2.png duration:1\n');
   const mediaPreview=await ensureVideoPreview(media);
   const mediaJson=await readFile(join(run,'exports','cache',mediaPreview.contentHash+'.json'),'utf8');
   expect(mediaJson).toContain('/preview-files/markcut/generated/'+mediaPreview.contentHash+'/file-0.png');
   expect(await readFile(join(run,'exports','generated',mediaPreview.contentHash,'file-0.png'))).toEqual(await readFile(photo));
   await writeFile(photo,Buffer.from('different-image-payload'));
   const modified=await ensureVideoPreview(media);
   expect(modified.contentHash).not.toBe(mediaPreview.contentHash);
   expect(await readFile(join(run,'exports','generated',mediaPreview.contentHash,'file-0.png'))).toEqual(Buffer.from('small-image-payload'));
  }finally{
   await rm(run,{recursive:true,force:true});
  }
 },20000);
});
