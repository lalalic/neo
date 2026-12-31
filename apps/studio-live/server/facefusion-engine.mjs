import fs from 'node:fs';
import path from 'node:path';
import {spawn} from 'node:child_process';
import {randomUUID} from 'node:crypto';
import {fileURLToPath} from 'node:url';


const revision='a498f3d6182e318fdb0d9ec0f597f1a15b7a559d';
export function createEngine({runtime,fail,program=fileURLToPath(new URL('./facefusion_worker.py',import.meta.url))}){
const python=path.join(runtime,'.venv/bin/python'),upstream=path.join(runtime,'upstream');
const minimumFree=8*1024**3;
const portraitRuntime=path.resolve(runtime,'../../studio-live-liveportrait-coreml/v1');
const portraitProgram=fileURLToPath(new URL('./liveportrait_worker.py',import.meta.url));
const portraitRevision='313d70b7273f5227cf08b00909e9577d786c66c5';
function portraitReadiness(){
  try{
    return readiness().available&&fs.existsSync(path.join(portraitRuntime,'.venv/bin/python'))&&fs.readFileSync(path.join(portraitRuntime,'ready'),'utf8').trim()===portraitRevision;
  }catch{return false;}
}
function marker(name){
  try{return fs.readFileSync(path.join(runtime,name),'utf8').trim()===revision;}catch{return false;}
}
function readiness(){
  if(!fs.existsSync(python)||(!marker('ready')&&!marker('models-ready')))return {available:false,reason:'models'};
  try{
    const disk=fs.statfsSync(runtime),free=disk.bavail*disk.bsize;
    if(free<minimumFree)return {available:false,reason:'disk',freeGiB:Math.round(free/1024**3*10)/10};
  }catch{return {available:false,reason:'disk'};}
  return marker('ready')?{available:true}:{available:false,reason:'verification'};
}
function jpeg(value){
  if(typeof value!=='string'||value.length>400000||!/^[A-Za-z0-9+/]+={0,2}$/.test(value))fail('JPEG 格式无效');
  const b=Buffer.from(value,'base64');
  if(b.length<100||b[0]!==255||b[1]!==216||b.at(-2)!==255||b.at(-1)!==217)fail('JPEG 格式无效');
  return value;
}
const owner=who=>{if(who!=='owner')fail('Not found',404);};
let active=null;
function close(s){
  if(!s)return;
  if(active===s)active=null;
  clearTimeout(s.idle);
  s.pending?.reject(Error('closed'));
  s.pending=null;
  s.child.stdin.destroy();s.child.kill('SIGKILL');
}
function keep(s){
  clearTimeout(s.idle);s.idle=setTimeout(()=>close(s),25000);s.idle.unref();
}
function begin(id,engine){
  const native=engine==='portrait';
  const s={id,engine,child:spawn(native?path.join(portraitRuntime,'.venv/bin/python'):python,[native?portraitProgram:program],{
    cwd:upstream,env:{...process.env,PYTHONPATH:upstream,PYTHONNOUSERSITE:'1',OMP_NUM_THREADS:'1',NEO_LIVEPORTRAIT_RUNTIME:portraitRuntime,NEO_FACEFUSION_RUNTIME:runtime},
    stdio:['pipe','pipe','ignore']
  }),pending:null,buffer:'',idle:null};
  active=s;
  s.child.stdin.on('error',()=>close(s));
  s.child.once('error',()=>close(s));s.child.once('exit',()=>close(s));
  s.child.stdout.setEncoding('utf8');
  s.child.stdout.on('data',data=>{
    if(active!==s)return;
    s.buffer+=data;
    if(s.buffer.length>550000){close(s);return;}
    const i=s.buffer.indexOf('\n');
    if(i<0)return;
    const line=s.buffer.slice(0,i);s.buffer=s.buffer.slice(i+1);
    const pending=s.pending;s.pending=null;
    if(!pending){close(s);return;}
    try{pending.resolve(JSON.parse(line));}catch{pending.reject(Error('invalid worker reply'));close(s);}
  });
  return s;
}
async function send(s,op,frame){
  if(s.pending)fail('上一帧正在处理',409);
  clearTimeout(s.idle);
  let timer;
  try{
    const answer=await new Promise((resolve,reject)=>{
      s.pending={resolve,reject};
      timer=setTimeout(()=>{close(s);reject(Error('timeout'));},op==='source'?45000:15000);
      s.child.stdin.write(JSON.stringify({op,jpeg:frame})+'\n');
    });
    if(!answer?.ok){close(s);fail(op==='source'?'源照片未通过检查，请使用清晰且仅有一张面孔的授权照片。':'FaceFusion 处理已停止。',422);}
    if(active===s)keep(s);
    return answer;
  }catch(e){
    close(s);
    if(e.status)throw e;
    fail('FaceFusion 本地推理超时或中断',503);
  }finally{clearTimeout(timer);}
}
process.once('exit',()=>close(active));
return {
  'GET api/facefusion/status':({who})=>{owner(who);return {...readiness(),busy:!!active,portraitAvailable:portraitReadiness(),model:'hyperswap_1a_256',version:'3.5.4'};},
  'POST api/facefusion/start':async({who,body})=>{
    owner(who);const ready=readiness();if(!ready.available)fail(ready.reason==='disk'?'推理节点磁盘空间不足（需至少 8 GiB）':'FaceFusion 本地模型尚未验证就绪',503);
    if(active)fail('推理服务正被另一个镜头使用',409);
    const engine=body.engine??'facefusion';
    if(!['facefusion','portrait'].includes(engine))fail('未知推理引擎',422);
    if(engine==='portrait'&&!portraitReadiness())fail('CoreML 肖像模型尚未验证就绪',503);
    const bytes=jpeg(body.jpeg);if(body.consent!==true)fail('需要照片及镜头处理确认');
    const id=body.id??randomUUID();if(typeof id!=='string'||!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(id))fail('会话无效');
    const s=begin(id,engine);const answer=await send(s,'source',bytes);
    return {id:s.id,engine:s.engine,model:answer.model,providers:answer.providers};
  },
  'POST api/facefusion/frame':async({who,body})=>{
    owner(who);const s=active;if(!s||body.id!==s.id)fail('实时会话已结束',410);
    const answer=await send(s,'frame',jpeg(body.jpeg));
    return answer.found?{found:true,jpeg:jpeg(answer.jpeg),ms:answer.ms}:{found:false};
  },
  'POST api/facefusion/stop':({who,body})=>{
    owner(who);if(active&&body.id===active.id)close(active);return {ok:true};
  }
};
}
