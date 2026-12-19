import {legacyModule} from './legacy-release.mjs';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';

const [importer,fixture]=process.argv.slice(2);
assert.ok(importer&&fixture,'pass binary paths for neos-store and chat-parity');
const {fresh,register,tool,owner}=await legacyModule('state.mjs');
const {modelRequest,sweepResponses}=await legacyModule('responses.mjs');
const root=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'neos-api-parity.')));
fs.chmodSync(root,0o700);
const cmd=(bin,args,input)=>{
 const p=spawnSync(bin,args,{input,encoding:'utf8'});
 assert.equal(p.status,0,p.stderr);
 return JSON.parse(p.stdout);
};
const remap=(v,ids)=>{
 if(Array.isArray(v))return v.map(x=>remap(x,ids));
 if(v&&typeof v==='object')return Object.fromEntries(Object.entries(v).map(([k,x])=>[k,remap(x,ids)]));
 return typeof v==='string'&&ids.has(v)?ids.get(v):v;
};
try{
 const now=Date.now(), state=fresh();
 const {workers}=register(state,{requestId:'registration',workers:Array.from({length:5},(_,i)=>({label:'Fixture '+i,worker:'/root/fixture_'+i}))},now);
 const w=workers[4],binding={seatId:w.seatId,runId:w.runId};
 owner(state,'mode',{seatId:w.seatId,slot:w.slot,generation:w.generation,mode:'api'});
 const source=path.join(root,'history.json'),db=path.join(root,'synthetic-parity.db');
 fs.writeFileSync(source,JSON.stringify(state),{mode:0o600});
 cmd(importer,['import',source,db]);
 const ids=new Map();
 let time=now;
 function both(operation,legacyArgs,nativeArgs=legacyArgs,{assign,at}={}){
  time=at??time+1;
  const native=cmd(fixture,[db],JSON.stringify({at:time,operation,args:nativeArgs})+'\n');
  let legacy;
  // Node commits expiration only on success, as the live service does.
  const copy=structuredClone(state);
  try{
   sweepResponses(copy,time);
   if(operation==='model'){
    const r=modelRequest(copy,legacyArgs,time);
    legacy={status:r.code,value:r.value};
   }else if(operation==='mode'){
    legacy={status:200,value:owner(copy,'mode',legacyArgs)};
   }else{
    const r=tool(copy,operation==='api-poll'?'dot.ask-questions':'dot.report',legacyArgs,time);
    legacy={status:200,value:r};
   }
   for(const k of Object.keys(state)) delete state[k];
   Object.assign(state,copy);
  }catch(e){legacy={status:e.status,error:e.message};}
  if(assign)assign(native,legacy,ids);
  assert.deepEqual(remap(native,ids),legacy,operation);
  return [native.value,legacy.value];
 }
 const submit=(key,input,prev)=>({action:'create',key,body:{model:'neo/dots',input,stream:false,
  ...(prev?{previous_response_id:prev}:{})}});
 const poll=(requestId)=>({...binding,requestId,action:'api-poll'});
 const report=(job,requestId,kind,text)=>({...binding,requestId,
  api:{responseId:job.responseId,leaseId:job.leaseId,kind,...(text?{text}:{})}});
 const saveResponse=(n,l,m)=>{if(n.value?.id&&l.value?.id)m.set(n.value.id,l.value.id);};
 const saveLease=(n,l,m)=>{if(n.value?.job&&l.value?.job)m.set(n.value.job.leaseId,l.value.job.leaseId);};
 const request=submit('one',[{role:'user',content:[{type:'input_text',text:'alpha'},{type:'input_text',text:'beta'}]}]);
 assert.deepEqual(both('model',request),[undefined,undefined]);
 both('api-poll',poll('heartbeat'));
 const [n1,l1]=both('model',request,request,{assign:saveResponse});
 both('model',request);
 both('model',submit('one','different'));
 both('model',{action:'get',id:l1.id},{action:'get',id:n1.id});
 const [nj,lj]=both('api-poll',poll('claim'),poll('claim'),{assign:saveLease});
 both('api-poll',poll('claim-repeat'));
 both('api-report',report(lj.job,'ask','question','Which version?'),report(nj.job,'ask','question','Which version?'));
 both('api-report',report(lj.job,'ask','question','Which version?'),report(nj.job,'ask','question','Which version?'));
 both('api-report',report(lj.job,'ask','question','Different?'),report(nj.job,'ask','question','Different?'));
 both('model',{action:'get',id:l1.id},{action:'get',id:n1.id});
 const [n2,l2]=both('model',submit('two','Second version',l1.id),submit('two','Second version',n1.id),{assign:saveResponse});
 const [np,lp]=both('api-poll',poll('claim-two'),poll('claim-two'),{assign:saveLease});
 assert.equal(np.job.context[0].question,true);
 both('model',{action:'cancel',id:l2.id},{action:'cancel',id:n2.id});
 both('api-report',report(lp.job,'late','completed','Too late'),report(np.job,'late','completed','Too late'));
 both('api-poll',poll('stop'));
 both('api-report',report(lp.job,'stop','stopped'),report(np.job,'stop','stopped'));
 const [n3,l3]=both('model',submit('three','Say done'),submit('three','Say done'),{assign:saveResponse});
 const [nq,lq]=both('api-poll',poll('third'),poll('third'),{assign:saveLease});
 both('api-report',report(lq.job,'complete','completed','Done'),report(nq.job,'complete','completed','Done'));
 both('model',{action:'get',id:l3.id},{action:'get',id:n3.id},{assign:(n,l,m)=>m.set(n.value.output[0].id,l.value.output[0].id)});
 const [n4,l4]=both('model',submit('four','Expire this'),submit('four','Expire this'),{assign:saveResponse});
 const [nr,lr]=both('api-poll',poll('fourth'),poll('fourth'),{assign:saveLease});
 both('model',{action:'get',id:l4.id},{action:'get',id:n4.id},{at:time+300_001});
 both('api-poll',poll('timed-out'));
 const change={seatId:w.seatId,slot:w.slot,generation:w.generation,mode:'chat'};
 assert.equal(both('mode',change)[0].draining,true);
 both('api-report',report(lr.job,'stopped-expired','stopped'),report(nr.job,'stopped-expired','stopped'));
 assert.equal(both('api-poll',poll('back-to-chat'))[0].status,'chat-mode');
 both('mode',{...change,generation:w.generation+1,mode:'api'});
 assert.equal(both('mode',{...change,mode:'api'})[0].mode,'api');
 console.log('Responses parity: idle, admission, retry, question, continuation, cancel, late output, completion and timeout.');
}finally{fs.rmSync(root,{recursive:true,force:true});}
