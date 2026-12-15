import {markcutRoot,configureTestHost} from './fixture.mjs';
import {describe,it,expect} from 'vitest';
import {mkdtemp,writeFile,mkdir,rm,readFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {execFileSync} from 'node:child_process';

describe('mobile single compiled timeline',()=>{
 it('ignores historical EDL sidecars and serves only the actual authored timeline',async()=>{
  const root=await mkdtemp(join(tmpdir(),'markcut-mobile-edl-'));
  await configureTestHost(root);
  try{
   const {ensureVideoPreview,getPreviewMedia}=await import('../preview.mjs');
   const file=join(root,'video.md');
   await mkdir(join(root,'input','media'),{recursive:true});
   await writeFile(join(root,'input','media','001.png'),Buffer.from('small-image-payload'));
   execFileSync('ffmpeg',['-v','error','-f','lavfi','-i','color=c=red:s=32x32:r=30','-t','3','-pix_fmt','yuv420p',join(root,'input','media','002.mp4')]);
   await writeFile(file,'---\nedl: ./video.edl.json\n---\n# video\nwidth:320 height:568 fps:24 layout:series\n## Main\n- image src:input/media/001.png duration:1\n');
   await writeFile(join(root,'video.edl.json'),JSON.stringify({schema_version:1,editorial_intent:'Show the quiet moment',edits:[
    {shot_id:'detail',source_src:'input/media/001.png',in_seconds:0,out_seconds:1,editor_reason:'Hold for quiet'},
    {shot_id:'fractional-cut',source_src:'input/media/002.mp4',in_seconds:0.1,out_seconds:0.966666667,timelineDuration:0.866666667,playbackSpeed:1},
    {shot_id:'retimed-cut',source_src:'input/media/002.mp4',in_seconds:0.2,out_seconds:1.933333333,timelineDuration:0.866666667,playbackSpeed:2}
   ]}));
   const preview=await ensureVideoPreview(file);
   const mobile=getPreviewMedia(preview.contentHash);
   expect(preview).not.toHaveProperty('edlCompiledUrl');
   expect(mobile.compiled.children.map((s:any)=>s.name)).toEqual(['Main']);
   expect(mobile).not.toHaveProperty('editorDecisions');
   expect((await readFile(join(root,'video.md'),'utf8'))).toContain('edl: ./video.edl.json');
  }finally{
   await rm(root,{recursive:true,force:true});
  }
 },20000);
});
