import test from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,readFileSync,writeFileSync,rmSync,statSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {normalizeAsr,toVtt,answer,videoParts,main,vtt,VTT_TIMEOUT_SECONDS,uploadQuality} from './bailian.mjs';
import {runVisioner,resolveMarkcutProfile} from './run-visioner.mjs';

test('normalize real-format Fun-ASR timing, retain speaker labels, never invent events',()=>{
 const raw={properties:{original_duration_in_milliseconds:2000},transcripts:[{sentences:[
  {begin_time:200,end_time:900,speaker_id:0,text:'你好。',words:[{begin_time:200,end_time:900,text:'你好',punctuation:'。'}]},
  {begin_time:1000,end_time:1800,text:'谢谢',words:[{begin_time:1000,end_time:1800,text:'谢谢'}]}
 ]}]};
 const doc=normalizeAsr(raw);
 assert.equal(doc.engine,'bailian-fun-asr');assert.equal(doc.audio_duration_secs,2);
 assert.deepEqual(doc.words,[{start:.2,end:.9,text:'你好。',speaker_id:'speaker_0',type:'word'},{start:1,end:1.8,text:'谢谢',speaker_id:'speaker_unknown',type:'word'}]);
 assert.equal(doc.audio_events,null);assert.match(toVtt(doc),/00:00:00\.200 --> 00:00:00\.900/);
 raw.transcripts[0].sentences[0].begin_time=null;
 assert.throws(()=>normalizeAsr(raw),/Invalid Fun-ASR sentence/);
 assert.equal(answer({content:' test '}),'test');assert.throws(()=>answer({}),/no text/);
});
test('compressed chunks cover original timeline, preserve audio and respect upload cap',t=>{
 const dir=mkdtempSync(join(tmpdir(),'bailian-unit-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));
 const src=join(dir,'source.mp4');
 execFileSync('ffmpeg',['-v','error','-y','-f','lavfi','-i','testsrc2=s=160x90:r=8:d=27','-f','lavfi','-i','sine=f=440:d=27','-c:v','libx264','-c:a','aac','-shortest',src]);
 const parts=videoParts(src,dir);
 assert.equal(parts[0].start,0);assert.ok(Math.abs(parts.at(-1).end-27)<.1);
 for(let i=0;i<parts.length;i++){
  const part=parts[i];assert.ok(statSync(part.file).size<=220000);
  if(i)assert.equal(part.start,parts[i-1].end);
  assert.ok(execFileSync('ffprobe',['-v','error','-select_streams','a:0','-show_entries','stream=index','-of','csv=p=0',part.file],{encoding:'utf8'}).trim());
 }
 assert.throws(()=>main(['vtt','--input',src,'--prompt','test']),/authorization/);
});
test('Bailian honors inference disabled and cannot accept product cache as explicit Bailian evidence',async t=>{
 const folder=mkdtempSync(join(tmpdir(),'bailian-profile-'));t.after(()=>rmSync(folder,{recursive:true,force:true}));
 writeFileSync(join(folder,'a.mov'),'test');
 const path=join(folder,'metadata.json'),mk=profile=>({'a.mov':{_visionProfile:profile,normalized:null,orientation:{status:'upright'},perception:{desc:'facts',speechStatus:'no-audio',subtitle:null,segments:{'0to1000':{vision:'facts'}}}}});
 writeFileSync(path,JSON.stringify(mk('product')));
 const calls=[],execute=async args=>{calls.push(args);writeFileSync(path,JSON.stringify(mk('product-bailian')))};
 const input={folder,execute,profile:'product-bailian'};
 await assert.rejects(runVisioner({...input,allowInference:false}),/inference was disabled/);
 const result=await runVisioner(input);
 assert.equal(result.markcut.invoked,true);assert.equal(calls[0].at(-1),resolveMarkcutProfile('product-bailian'));
 assert.equal((await runVisioner(input)).markcut.reused,true);
 assert.equal(calls.length,1);
});


test('VTT retries only one timed-out chunk and reuses verified successful chunks',t=>{
 const dir=mkdtempSync(join(tmpdir(),'bailian-retry-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));
 const src=join(dir,'source.mp4');writeFileSync(src,'source');
 const parts=[{file:src,start:0,end:25},{file:src,start:25,end:50}];let calls=0;
 const invoke=(args,timeout)=>{assert.equal(timeout,240);assert.equal(timeout,VTT_TIMEOUT_SECONDS);calls++;if(calls===2)throw Object.assign(Error('timeout'),{timedOut:true});return {content:'ORIENTATION_CW=0; CONFIDENCE=high\nchunk '+calls};};
 const out=vtt(src,'prompt',{invoke,makeParts:()=>parts});assert.equal(calls,3);assert.match(out,/chunk 1/);assert.match(out,/chunk 3/);
 assert.equal(vtt(src,'prompt',{invoke:()=>{throw Error('unexpected provider charge')},makeParts:()=>parts}),out);
});
test('VTT stops on second timeout or non-timeout and fences uncertain cross-run retries',t=>{
 const dir=mkdtempSync(join(tmpdir(),'bailian-fence-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));
 const src=join(dir,'source.mp4');writeFileSync(src,'source');const parts=[{file:src,start:0,end:25},{file:src,start:25,end:50}];let calls=0;
 const invoke=()=>{calls++;if(calls===1)return {content:'first chunk'};throw Object.assign(Error('timeout'),{timedOut:true});};
 assert.throws(()=>vtt(src,'prompt',{invoke,makeParts:()=>parts}),/timeout/);assert.equal(calls,3);
 assert.throws(()=>vtt(src,'prompt',{invoke,makeParts:()=>parts}),/Uncertain prior/);assert.equal(calls,3);
 assert.throws(()=>vtt(src,'new prompt',{invoke:()=>{calls++;throw Error('auth rejected')},makeParts:()=>parts}),/auth rejected/);assert.equal(calls,4);
});

test('VTT preserves selected dimensions and original timeline under the same upload cap',t=>{
 const dir=mkdtempSync(join(tmpdir(),'bailian-quality-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));
 const src=join(dir,'source.mp4');
 execFileSync('ffmpeg',['-v','error','-y','-f','lavfi','-i','testsrc2=s=1280x720:r=8:d=4','-c:v','libx264','-preset','ultrafast',src]);
 for(const [quality,expected] of [['low',360],['medium',720],['high',1080],['original',1280]]){
  const parts=videoParts(src,dir,uploadQuality(quality));
  assert.equal(parts[0].start,0);assert.ok(Math.abs(parts.at(-1).end-4)<.1);
  for(let i=0;i<parts.length;i++){
   const p=parts[i];assert.ok(statSync(p.file).size<=220000);
   if(i)assert.equal(p.start,parts[i-1].end);
   const size=JSON.parse(execFileSync('ffprobe',['-v','error','-select_streams','v:0','-show_entries','stream=width,height','-of','json',p.file],{encoding:'utf8'})).streams[0];
   assert.equal(Math.max(size.width,size.height),expected);
  }
 }
 assert.throws(()=>uploadQuality('ultra'),/Invalid input quality/);
 assert.throws(()=>uploadQuality('high','360'),/Invalid VTT input max dimension/);
});
test('VTT quality is part of the chunk cache identity',t=>{
 const dir=mkdtempSync(join(tmpdir(),'bailian-quality-cache-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));
 const src=join(dir,'source.mp4');writeFileSync(src,'source');const parts=[{file:src,start:0,end:2}];
 let calls=0;
 const invoke=()=>({content:'observation '+ ++calls});
 const makeParts=()=>parts;
 assert.equal(vtt(src,'prompt',{invoke,makeParts}),'observation 1');
 assert.equal(vtt(src,'prompt',{invoke,makeParts,quality:uploadQuality('high')}),'observation 2');
 assert.equal(vtt(src,'prompt',{invoke,makeParts,quality:uploadQuality('high')}),'observation 2');
 assert.equal(calls,2);
});

test('a high-quality sub-frame tail is rebalanced without dropping source time',t=>{
 const dir=mkdtempSync(join(tmpdir(),'bailian-quality-tail-'));t.after(()=>rmSync(dir,{recursive:true,force:true}));
 const src=join(dir,'source.mp4');
 execFileSync('ffmpeg',['-v','error','-y','-f','lavfi','-i','testsrc2=s=1280x720:r=8:d=3.125','-c:v','libx264','-preset','ultrafast',src]);
 const parts=videoParts(src,dir,uploadQuality('high'));
 assert.equal(parts[0].start,0);assert.ok(Math.abs(parts.at(-1).end-3.125)<.1);
 assert.ok(parts.every(p=>p.end-p.start>=.75&&p.end-p.start<=3));
 for(const p of parts)assert.ok(statSync(p.file).size<=220000);
});
