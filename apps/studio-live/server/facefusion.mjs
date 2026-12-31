import fs from 'node:fs';
import path from 'node:path';
import {fail,neoHome} from '#service';
import {createEngine} from './facefusion-engine.mjs';
const runtime=path.join(neoHome(),'data/app/studio-live-facefusion/v3.5.4');
const local=createEngine({runtime,fail});
const nodeKey=path.join(runtime,'work-token');
const base='http://127.0.0.1:28790/';
const route=(op)=> (op==='status'?'GET':'POST')+' api/facefusion/'+op;
function owner(who){if(who!=='owner')fail('Not found',404);}
async function remote(op,body){
  let key;
  try{key=fs.readFileSync(nodeKey,'utf8').trim();if(!/^[a-f0-9]{64}$/.test(key))throw Error();}
  catch{fail('Worknode 尚未配置',503);}
  let res,data;
  try{
    res=await fetch(base+op,{method:op==='status'?'GET':'POST',headers:{authorization:'Bearer '+key,'content-type':'application/json'},body:op==='status'?undefined:JSON.stringify(body),signal:AbortSignal.timeout(op==='status'?1500:op==='start'?50000:20000)});
    data=await res.json();
  }catch{fail('Worknode 私有连接中断',503);}
  if(!res.ok)fail(data.error||'Worknode 推理失败',res.status);
  return data;
}
async function call(op,ctx){
  owner(ctx.who);if(op==='start'&&!['facefusion','portrait'].includes(ctx.body?.engine??'facefusion'))fail('未知推理引擎',422);const node=ctx.body?.node??'master';
  if(node==='master')return local[route(op)](ctx);
  if(node==='work'){
    if(op==='start'&&ctx.body?.engine==='portrait'){
      const state=await remote('status');if(!state.portraitAvailable)fail('Worknode CoreML 肖像引擎尚未部署',503);
    }
    return remote(op,ctx.body);
  }
  fail('未知推理节点',422);
}
export const faceFusionRoutes={
  [route('status')]:async(ctx)=>{
    owner(ctx.who);
    const master=local[route('status')](ctx);
    let work;try{work=await remote('status');}catch{work={available:false,reason:'offline',busy:false};}
    return {...master,nodes:{master,work}};
  },
  ...Object.fromEntries(['start','frame','stop'].map(op=>[route(op),ctx=>call(op,ctx)]))
};
