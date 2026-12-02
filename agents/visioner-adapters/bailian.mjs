#!/usr/bin/env node
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {existsSync,mkdirSync,mkdtempSync,readFileSync,renameSync,rmSync,statSync,writeFileSync} from 'node:fs';
import {basename,dirname,extname,join,resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';

const MAX_BYTES=220000;
// Keep the transport's established hard byte cap at every quality. Higher
// resolution spends the budget on shorter pieces, never on larger uploads.
const uploadPresets={
 low:{dimension:360,crf:32,rate:42,seconds:25},
 medium:{dimension:720,crf:25,rate:210,seconds:5},
 high:{dimension:1080,crf:21,rate:380,seconds:3},
 original:{dimension:null,crf:19,rate:420,seconds:2.5},
};
export function uploadQuality(name='low',dimension){
 if(typeof name!=='string'||!Object.hasOwn(uploadPresets,name))throw Error('Invalid input quality');
 const quality={name,...uploadPresets[name]};
 if(dimension!==undefined){
  const n=dimension==='original'?null:Number(dimension);
  if(n===null?name!=='original':(!Number.isSafeInteger(n)||n<2||n>16384||name==='original'||(name!=='low'&&n!==quality.dimension)))
   throw Error('Invalid VTT input max dimension');
  quality.dimension=n;
 }
 return quality;
}
export const VTT_TIMEOUT_SECONDS=240;
const BASE='https://dashscope.aliyuncs.com/compatible-mode/v1';
const hash=p=>createHash('sha256').update(readFileSync(p)).digest('hex');
function command(bin,args,{timeout=180000}={}){
 const r=spawnSync(bin,args,{encoding:'utf8',timeout,maxBuffer:32*1024*1024,env:process.env});
 if(r.error||r.status!==0){
  const error=Error(bin+' failed ('+(r.error?.code||r.status)+')');
  // Classify only transport/deadline failures; never expose provider stderr or credentials.
  error.timedOut=r.error?.code==='ETIMEDOUT'||(bin==='bl'&&/\b(?:timed out|timeout exceeded|deadline exceeded|request timeout|context deadline exceeded)\b/i.test(String(r.stderr||'')));
  throw error;
 }
 return r.stdout;
}
function bl(args,seconds=100){
 return JSON.parse(command('bl',[...args,'--base-url',BASE,'--output','json','--quiet','--timeout',String(seconds)],{timeout:(seconds+50)*1000}));
}
export function answer(doc){
 const c=doc?.content ?? doc?.output?.choices?.[0]?.message?.content ?? doc?.choices?.[0]?.message?.content;
 const text=typeof c==='string'?c:Array.isArray(c)?c.map(x=>x.text||'').join(''):'';
 if(!text.trim())throw Error('Bailian returned no text');
 return text.trim();
}
export function normalizeAsr(doc){
 const transcripts=doc?.transcripts;
 if(!Array.isArray(transcripts)||!transcripts.length)throw Error('Missing Fun-ASR transcripts');
 const sentences=[],words=[];
 for(const tr of transcripts){
  if(!Array.isArray(tr.sentences))throw Error('Missing Fun-ASR sentences');
  for(const s of tr.sentences){
   const start=typeof s.begin_time==='number'?s.begin_time/1000:NaN,end=typeof s.end_time==='number'?s.end_time/1000:NaN;
   if(!Number.isFinite(start)||!Number.isFinite(end)||start<0||end<=start||typeof s.text!=='string')throw Error('Invalid Fun-ASR sentence');
   const speaker_id=s.speaker_id==null?'speaker_unknown':'speaker_'+String(s.speaker_id);
   if(!/^(speaker_unknown|speaker_\d+)$/.test(speaker_id))throw Error('Invalid speaker label');
   sentences.push({start,end,text:s.text,speaker_id});
   for(const w of s.words||[]){
    const a=typeof w.begin_time==='number'?w.begin_time/1000:NaN,b=typeof w.end_time==='number'?w.end_time/1000:NaN;
    if(!Number.isFinite(a)||!Number.isFinite(b)||a<0||b<a||typeof w.text!=='string')throw Error('Invalid Fun-ASR word');
    words.push({start:a,end:b,text:w.text+(w.punctuation||''),speaker_id,type:'word'});
   }
  }
 }
 sentences.sort((a,b)=>a.start-b.start); words.sort((a,b)=>a.start-b.start);
 return {engine:'bailian-fun-asr',audio_duration_secs:Number.isFinite(doc.properties?.original_duration_in_milliseconds)?doc.properties.original_duration_in_milliseconds/1000:null,sentences,words,text:sentences.map(s=>s.text).join('\n'),audio_events:null,speaker_attribution:'model_diarization_not_identity'};
}
const time=seconds=>{const ms=Math.round(seconds*1000);return [Math.floor(ms/3600000),Math.floor(ms/60000)%60,Math.floor(ms/1000)%60].map(n=>String(n).padStart(2,'0')).join(':')+'.'+String(ms%1000).padStart(3,'0')};
export const toVtt=doc=>'WEBVTT\n\n'+doc.sentences.map(s=>time(s.start)+' --> '+time(s.end)+'\n'+s.text.replace(/[<>]/g,'').replace(/\r?\n/g,' ')+'\n').join('\n');
function atomic(path,data){const tmp=path+'.'+process.pid+'.tmp';writeFileSync(tmp,data,{mode:0o600});renameSync(tmp,path)}
export function transcribe(input,output){
 mkdirSync(output,{recursive:true});
 const stem=basename(input,extname(input)), prefix=join(output,stem);
 const raw=prefix+'.fun-asr.json', normalized=prefix+'.transcript.json', source=prefix+'.fun-asr-source.json', vtt=prefix+'.vtt', pending=prefix+'.fun-asr-pending.json';
 const digest=hash(input);
 if([raw,normalized,source].every(existsSync)){
  const m=JSON.parse(readFileSync(source,'utf8'));
  if(m.engine==='bailian-fun-asr'&&m.model==='fun-asr'&&m.input_sha256===digest&&m.raw_sha256===hash(raw)&&m.transcript_sha256===hash(normalized)){
   atomic(vtt,toVtt(JSON.parse(readFileSync(normalized,'utf8'))));rmSync(pending,{force:true});return;
  }
  throw Error('Existing Fun-ASR cache does not match input');
 }
 if([raw,normalized,source,pending].some(existsSync))throw Error('Incomplete or uncertain Fun-ASR submission; inspect before retry');
 writeFileSync(pending,JSON.stringify({engine:'bailian-fun-asr',input_sha256:digest,submitted_at:new Date().toISOString()}),{flag:'wx',mode:0o600});
 const tmp=mkdtempSync(join(tmpdir(),'bailian-stt-'));
 try{
  const out=join(tmp,'raw.json');
  bl(['speech','recognize','--url',input,'--model','fun-asr','--language','zh','--diarization','--out',out],300);
  const bytes=readFileSync(out), doc=normalizeAsr(JSON.parse(bytes));
  atomic(raw,bytes);atomic(normalized,JSON.stringify(doc,null,2));
  atomic(source,JSON.stringify({engine:doc.engine,model:'fun-asr',input_sha256:digest,raw_sha256:hash(raw),transcript_sha256:hash(normalized),observed_at:new Date().toISOString()},null,2));
  atomic(vtt,toVtt(doc));
  rmSync(pending,{force:true});
 }finally{rmSync(tmp,{recursive:true,force:true})}
}
function duration(p){const n=Number(command('ffprobe',['-v','error','-show_entries','format=duration','-of','default=nw=1:nk=1',p]).trim());if(!Number.isFinite(n)||n<=0)throw Error('Invalid video duration');return n}
export function videoParts(input,dir,quality=uploadQuality()){
 const total=duration(input),parts=[];
 function make(start,length){
  const file=join(dir,'part-'+parts.length+'.mp4');
  const filter=(length<.5?'fps=2:round=up,':'fps=2,')+(quality.dimension===null?'null':"scale='min("+quality.dimension+",iw)':'min("+quality.dimension+",ih)':force_original_aspect_ratio=decrease")+',pad=ceil(iw/2)*2:ceil(ih/2)*2';
  command('ffmpeg',['-v','error','-y','-ss',String(start),'-i',input,'-t',String(length),'-map','0:v:0','-map','0:a:0?','-map_metadata','-1','-map_chapters','-1','-vf',filter,'-c:v','libx264','-preset','medium','-crf',String(quality.crf),'-maxrate',quality.rate+'k','-bufsize',(quality.rate*2)+'k','-c:a','aac','-b:a','24k','-ac','1','-ar','24000','-movflags','+faststart',file]);
  if(statSync(file).size>MAX_BYTES){rmSync(file);if(length<(quality.name==='low'?2:1))throw Error('Cannot shrink video to upload budget at requested input quality');make(start,length/2);make(start+length/2,length/2);return}
  if(Math.abs(duration(file)-length)>0.75)throw Error('Shrink duration mismatch');
  parts.push({file,start,end:start+length});
 }
 // Avoid a sub-frame tail after fixed-size pieces; rebalance the final two
 // intervals without exceeding the chosen duration or losing source time.
 for(let start=0;start<total;){
  const remaining=total-start;
  const length=remaining>quality.seconds&&remaining-quality.seconds<.75?remaining/2:Math.min(quality.seconds,remaining);
  if(length<=0)break;
  make(start,length);
  start=length===remaining?total:start+length;
 }
 return parts;
}
// A source-authorized VTT request may use one bounded timeout retry. Keep
// successful chunks private and source/prompt/model bound across reruns.
export function vtt(input,prompt,{invoke=bl,makeParts=videoParts,quality=uploadQuality()}={}){
 const dir=mkdtempSync(join(tmpdir(),'bailian-vtt-'));
 const cache=join(dirname(input),'.bailian-vtt-cache');
 const sourceSha=hash(input),promptSha=createHash('sha256').update(prompt).digest('hex');
 let retried=false;
 try{
  mkdirSync(cache,{recursive:true,mode:0o700});
  const parts=makeParts(input,dir,quality),results=[];
  for(const p of parts){
   const identity={version:2,model:'qwen3.8-omni-flash',sourceSha,promptSha,start:p.start,end:p.end,quality};
   const key=createHash('sha256').update(JSON.stringify(identity)).digest('hex');
   const saved=join(cache,key+'.json'),pending=join(cache,key+'.pending');
   if(existsSync(saved)){
    const doc=JSON.parse(readFileSync(saved,'utf8'));
    if(JSON.stringify(doc.identity)!==JSON.stringify(identity)||typeof doc.text!=='string'||!doc.text.trim())throw Error('Invalid VTT chunk cache');
    results.push(doc.text);continue;
   }
   if(existsSync(pending))throw Error('Uncertain prior VTT chunk submission; inspect before retry');
   writeFileSync(pending,JSON.stringify(identity),{flag:'wx',mode:0o600});
   const args=['omni','--model',identity.model,'--video',p.file,'--text-only','--message',prompt+'\nThis upload is a piece of the provided clip, covering clip-relative seconds '+p.start.toFixed(3)+' to '+p.end.toFixed(3)+'. Describe only this upload; use timestamps relative to its first frame (zero).','--max-tokens','1800'];
   let text;
   try{text=answer(invoke(args,VTT_TIMEOUT_SECONDS));}
   catch(error){
    if(!error.timedOut||retried)throw error;
    retried=true;
    console.error('Bailian VTT: timeout; one authorized bounded retry for current chunk');
    text=answer(invoke(args,VTT_TIMEOUT_SECONDS));
   }
   atomic(saved,JSON.stringify({identity,text}));rmSync(pending,{force:true});results.push(text);
  }
  if(results.length===1)return results[0];
  // Only assert orientation when all chunks agree on the machine marker.
  const markers=results.map(t=>t.match(/^\s*(ORIENTATION_CW=(?:0|90|180|270|uncertain);\s*CONFIDENCE=(?:high|low))\b/i)?.[1]);
  const marker=markers[0]&&markers.every(x=>x===markers[0])?markers[0]:'ORIENTATION_CW=uncertain; CONFIDENCE=low';
  return marker+'\n'+results.map((t,i)=>'['+parts[i].start.toFixed(3)+'–'+parts[i].end.toFixed(3)+'s; observations use local time from this range start] '+t.replace(/^\s*ORIENTATION_CW=[^\n]*\n?/i,'')).join('\n');
 }finally{rmSync(dir,{recursive:true,force:true})}
}
export function main(args){
 const mode=args.shift(),inputs=[];let prompt='',output,confirm=false,qualityName,dimension;
 while(args.length){const flag=args.shift();if(flag==='--confirm-cloud-upload'){confirm=true;continue}
  if(flag==='--input'){while(args.length&&!args[0].startsWith('--'))inputs.push(resolve(args.shift()));continue}
  if(!args.length)throw Error('Missing option value');
  const value=args.shift();if(flag==='--prompt')prompt=value;else if(flag==='--output-dir')output=resolve(value);else if(flag==='--sample-interval'){}else if(flag==='--input-quality'){if(qualityName!==undefined)throw Error('Duplicate input quality');qualityName=value}else if(flag==='--max-dimension'){if(dimension!==undefined)throw Error('Duplicate max dimension');dimension=value}else throw Error('Unknown option');
 }
 if(!confirm)throw Error('Explicit source-specific cloud authorization required');
 if(!inputs.length||inputs.some(p=>!existsSync(p)))throw Error('Missing input media');
 if(mode==='stt'&&inputs.length===1&&output){transcribe(inputs[0],output);return}
 if(!prompt.trim())throw Error('Missing perception prompt');
 const quality=uploadQuality(qualityName,dimension);
 if(mode==='itt'){
  const args=inputs.length===1?['vision','describe','--image',inputs[0],'--prompt',prompt,'--model','qwen3-vl-plus']:['omni','--model','qwen3.8-omni-flash','--text-only',...inputs.flatMap(p=>['--image',p]),'--message',prompt];
  console.log(answer(bl(args)));
 }else if(mode==='vtt'&&inputs.length===1)console.log(vtt(inputs[0],prompt,{quality}));
 else throw Error('Invalid adapter invocation');
}
if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href){try{main(process.argv.slice(2))}catch(e){console.error('Bailian adapter: '+e.message);process.exitCode=1}}
