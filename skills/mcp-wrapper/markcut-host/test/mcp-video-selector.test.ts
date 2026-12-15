import {markcutRoot,configureTestHost} from './fixture.mjs';
import {describe,it,expect} from 'vitest';
import {mkdtemp,writeFile,mkdir,rm,readFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

describe('one video selector for original, named variants, and collected documents',()=>{
 it('compiles and publishes every named variant without modifying the authored film',async()=>{
  const root=await mkdtemp(join(tmpdir(),'markcut-video-selector-'));
  await configureTestHost(root);
  try {
   const {ensureVideoPreview,getPreviewMedia}=await import('../preview.mjs');
   await mkdir(join(root,'input','media'),{recursive:true});
   await writeFile(join(root,'input','media','frame.png'),Buffer.from('media'));
   const film=join(root,'video.md');
   const markdown=['---','edl: ./video.edl.json','vision_meta: ./input/media/metadata.json','previews:','  - title: Director Story','    path: ./story.md','  - title: Review','    path: ./review.md','---','# video',
    'width:320 height:568 fps:24 layout:series','','## Main',
    '- image src:input/media/frame.png duration:1','','# landscape',
    'width:640 height:360 fps:24','','# square',
    'width:480 height:480 fps:24',''].join('\n');
   await writeFile(film,markdown);
   await writeFile(join(root,'input','media','metadata.json'),JSON.stringify({'frame.png':{width:320,perception:'red berry'}}));
   await writeFile(join(root,'story.md'),'# 散步故事\n\n## Hook\n红果');
   await writeFile(join(root,'review.md'),'# Review\nPASS');
   await writeFile(join(root,'video.edl.json'),JSON.stringify({schema_version:1,
    edits:[{shot_id:'intro',source_src:'input/media/frame.png',in_seconds:0,out_seconds:1,editor_reason:'Hold the opening'}]}));
   const preview=await ensureVideoPreview(film);
   const media=getPreviewMedia(preview.contentHash);
   expect([media.compiled.width,media.compiled.height]).toEqual([320,568]);
   expect(media.documents.map((doc:any)=>doc.title)).toEqual(['Vision Metadata','Director Story','Review']);
   expect(media.documents[1].markdown).toContain('红果');
   expect(media.documents[0]).toMatchObject({title:'Vision Metadata',kind:'vision'});
   expect(JSON.parse(media.documents[0].markdown)['frame.png'].width).toBe(320);
   expect(preview.hasDocuments).toBe(true);
   expect(Object.keys(media.variants)).toEqual(['landscape','square']);
   expect([media.variants.landscape.width,media.variants.landscape.height]).toEqual([640,360]);
   expect([media.variants.square.width,media.variants.square.height]).toEqual([480,480]);
   expect(media).not.toHaveProperty('editorDecisions');
   expect(preview).not.toHaveProperty('edlCompiledUrl');
   expect(JSON.parse(await readFile(join(root,'exports','cache',preview.contentHash+'.variants.json'),'utf8')))
     .toHaveProperty('landscape');
   expect(await readFile(film,'utf8')).toBe(markdown);
   await writeFile(join(root,'story.md'),'# New story');
   const next=await ensureVideoPreview(film);
   expect(next.contentHash).not.toBe(preview.contentHash);
   expect(getPreviewMedia(next.contentHash).documents[1].markdown).toBe('# New story');
   expect(getPreviewMedia(preview.contentHash).documents[1].markdown).toContain('红果');
   expect(getPreviewMedia(next.contentHash).documents[1].id).toBe(media.documents[1].id);
   expect(await readFile(film,'utf8')).toBe(markdown);
   // Validate published resource while the test's Neo origin and export directory
   // are set; CI has no actual NeoY deployment.json.
   const {buildPreviewHtml}=await import('../preview.mjs');
   const html=buildPreviewHtml();
   expect(html).toContain('id="markcut-video-selector-slot"');
   expect(html).not.toContain('id="review-delivery-mode"');
  } finally {
   await rm(root,{recursive:true,force:true});
  }
 },25000);
 it('ships a right-hand selector without a separate mode label or EDL tab bar',async()=>{
  const {readFileSync}=await import('node:fs');
  const app=readFileSync(join(markcutRoot,'src/mcp/remotion-app.tsx'),'utf8');
  expect(app).toContain('id="markcut-video-selector"');
  expect(app).not.toContain('editor-decisions');
  expect(app).not.toContain('role="tablist"');
  expect(app).not.toContain('Editorial view · Switch to Video');
 });
});
