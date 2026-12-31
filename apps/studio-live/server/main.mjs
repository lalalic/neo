import fs from 'node:fs';
import path from 'node:path';
import {spawn} from 'node:child_process';
import {randomUUID} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {serve,fail,FileReply,neoHome,dataFolder} from '#service';
import {faceFusionRoutes} from './facefusion.mjs';

const root=path.join(dataFolder(),'scans');
const runtime=path.join(neoHome(),'data/app/sprite-studio-gnm/runtime-gnm-v4');
const script=fileURLToPath(new URL('./fit_head.py',import.meta.url));
const python=path.join(runtime,'.venv/bin/python');
const poses=new Set(['neutral','left','right','blink','jawOpen','smile']);
fs.mkdirSync(root,{recursive:true,mode:0o700});
const receipt=path.join(root,'latest.json');
let job=null,child=null,timer=null,cancelled=false;
const persist=()=>{
  const tmp=receipt+'.tmp';fs.writeFileSync(tmp,JSON.stringify(job),{mode:0o600});fs.renameSync(tmp,receipt);
};
function removeInputs(dir){
  if(!fs.existsSync(dir))return;
  for(const name of fs.readdirSync(dir))if(/^\d+\.jpg$|^samples\.json$/.test(name))fs.rmSync(path.join(dir,name),{force:true});
}
try{
  job=JSON.parse(fs.readFileSync(receipt,'utf8'));
  if(job&&!/^[0-9a-f-]{36}$/.test(job.id))job=null;
  if(job?.status==='running'){fs.rmSync(path.join(root,job.id),{recursive:true,force:true});job=job.previous||{id:job.id,status:'interrupted',error:'运行中断，请重新采集。'};persist();}
}catch{job=null;}
// Startup follows service stop; clean any stills left if a crash occurred
// before the job receipt was committed. Never scan outside this app folder.
for(const entry of fs.readdirSync(root,{withFileTypes:true})){
  if(entry.isDirectory()&&/^[0-9a-f-]{36}$/.test(entry.name))removeInputs(path.join(root,entry.name));
}
const owner=who=>{if(who!=='owner')fail('Not found',404);};
const state=()=>({available:[python,...['manifest.json','glr/metadata.json','glr/model.tflite','gmr/metadata.json','gmr/model.tflite','shape/gnm_head.npz'].map(f=>path.join(runtime,'weights',f))].every(f=>fs.existsSync(f)),job:job&&Object.fromEntries(Object.entries(job).filter(([k])=>k!=='previous'))});
function finish(id,code){
  if(!job||job.id!==id||job.status!=='running')return;
  clearTimeout(timer);child=null;
  const dir=path.join(root,id);removeInputs(dir);
  try{
    if(code!==0)throw Error('GNM failed');
    const report=JSON.parse(fs.readFileSync(path.join(dir,'result.json'),'utf8'));
    const bytes=fs.readFileSync(path.join(dir,'head.glb'));
    if(bytes.length<28||bytes.length>12*1024*1024||bytes.toString('ascii',0,4)!=='glTF'||bytes.readUInt32LE(8)!==bytes.length)throw Error('Invalid GLB');
    const previous=job.previous;
    job={id,status:'ready',report};
    if(previous)fs.rmSync(path.join(root,previous.id),{recursive:true,force:true});
  }catch{
    const error=cancelled?'已取消生成。':'GNM 未能生成模型。请确保画面中只有一张清晰的人脸，再尝试。';
    const previous=job.previous;
    fs.rmSync(dir,{recursive:true,force:true});
    job=previous?{...previous,last_error:error}:{id,status:cancelled?'cancelled':'failed',error};
  }
  persist();
}
function validate(samples){
  if(!Array.isArray(samples)||samples.length<1||samples.length>8)fail('请采集 1–8 张照片。');
  if(!samples.some(s=>s?.pose==='neutral'||s?.pose==='left'||s?.pose==='right'))fail('请先采集正脸。');
  return samples.map(s=>{
    if(!poses.has(s?.pose)||typeof s.jpeg!=='string'||s.jpeg.length>400000||!/^[A-Za-z0-9+/]+={0,2}$/.test(s.jpeg))fail('照片格式无效。');
    const bytes=Buffer.from(s.jpeg,'base64');
    if(bytes.length<100||bytes[0]!==255||bytes[1]!==216||bytes.at(-2)!==255||bytes.at(-1)!==217)fail('只接受 JPEG 照片。');
    return {pose:s.pose,bytes};
  });
}
serve({
 ...faceFusionRoutes,
 'GET api/status':({who})=>{owner(who);return state();},
 'POST api/generate':({who,body})=>{
   owner(who);if(child||job?.status==='running')fail('模型正在生成。',409);
   if(!state().available)fail('Neo Master 缺少 GNM 本地环境。',503);
   const samples=validate(body.samples);
   const id=randomUUID(),dir=path.join(root,id);fs.mkdirSync(dir,{mode:0o700});
   const listing=[];
   try{
     for(const [i,s] of samples.entries()){
       const file=i+'.jpg';fs.writeFileSync(path.join(dir,file),s.bytes,{mode:0o600});listing.push({file,pose:s.pose});
     }
     fs.writeFileSync(path.join(dir,'samples.json'),JSON.stringify(listing),{mode:0o600});
     const prior=job;cancelled=false;
     job={id,status:'running',frames:listing.length,...(prior?.status==='ready'?{previous:prior}:{})};persist();
     child=spawn(python,[script,'--weights',path.join(runtime,'weights'),'--folder',dir],{
       env:{...process.env,PYTHONPATH:path.join(runtime,'upstream'),PYTHONNOUSERSITE:'1'},stdio:['ignore','ignore','ignore']
     });
     child.once('error',()=>finish(id,1));child.once('exit',code=>finish(id,code));
     timer=setTimeout(()=>child?.kill('SIGKILL'),180000);
     return state();
   }catch(e){fs.rmSync(dir,{recursive:true,force:true});if(job?.id===id){job=job.previous||{id,status:'failed',error:'无法开始生成。'};persist();}throw e;}
 },
 'POST api/cancel':({who})=>{owner(who);if(child){cancelled=true;child.kill('SIGKILL');}return state();},
 'GET media':({who,id})=>{owner(who);if(job?.status!=='ready'||id!==job.id+'/head.glb')return null;return new FileReply(path.join('scans',job.id,'head.glb'));},
 'POST api/forget':({who})=>{
   owner(who);if(job?.status==='running')fail('请先停止生成。',409);
   if(job)fs.rmSync(path.join(root,job.id),{recursive:true,force:true});
   job=null;persist();return state();
 }
},{limit:3500000});
