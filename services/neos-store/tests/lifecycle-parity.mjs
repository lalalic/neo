import {legacyModule} from './legacy-release.mjs';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
const [importer,fixture]=process.argv.slice(2);
const {fresh,register,owner,stop,terminal,tool,recover,intents}=await legacyModule('state.mjs');
const root=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'neos-lifecycle-parity.')));
function run(bin,args,input){
 const r=spawnSync(bin,args,{input,encoding:'utf8'});
 assert.equal(r.status,0,r.stderr);return JSON.parse(r.stdout);
}
try{
 const legacy=fresh(), source=path.join(root,'fixture.json'),db=path.join(root,'synthetic-parity.db');
 fs.writeFileSync(source,JSON.stringify(legacy),{mode:0o600});
 run(importer,['import',source,db]);
 const rightToLeft=new Map(),leftToRight=new Map(),hex=/^[a-f0-9]{48}$/;
 function translate(v){
  if(Array.isArray(v))return v.map(translate);
  if(v&&typeof v==='object')return Object.fromEntries(Object.entries(v).map(([k,x])=>[k,translate(x)]));
  return leftToRight.get(v)??v;
 }
 function compare(native,expected,p=''){
  if(typeof native==='string'&&typeof expected==='string'&&hex.test(native)&&hex.test(expected)){
   assert.equal(rightToLeft.get(native)??expected,expected,p);
   assert.equal(leftToRight.get(expected)??native,native,p);
   rightToLeft.set(native,expected);leftToRight.set(expected,native);return;
  }
  if(Array.isArray(expected)){
   assert.ok(Array.isArray(native),p);assert.equal(native.length,expected.length,p);
   for(let i=0;i<expected.length;i++)compare(native[i],expected[i],p+'.'+i);
  }else if(expected&&typeof expected==='object'){
   assert.ok(native&&typeof native==='object'&&!Array.isArray(native),p);
   assert.deepEqual(Object.keys(native).sort(),Object.keys(expected).sort(),p);
   for(const [k,x] of Object.entries(expected))compare(native[k],x,p+'.'+k);
  }else assert.deepEqual(native,expected,p);
 }
 const handlers={register,stop,terminal,recover,intents,close:(s,a)=>owner(s,'close',a),'delete-archive':(s,a)=>owner(s,'delete-archive',a),
  life:(s,a,at)=>tool(s,a.name,a.args,at),open:(s,a,at)=>tool(s,'dot.ask-questions',a,at),
  answer:(s,a)=>owner(s,'answer',a),poll:(s,a,at)=>tool(s,'dot.ask-questions',a,at)};
 let now=Date.now()+500;
 function both(operation,args,expectedStatus=200){
  now+=1;
  const native=run(fixture,[db],JSON.stringify({at:now,operation,args:translate(args)})+'\n');
  const state=structuredClone(legacy);
  let control;
  try{
   control={status:200,value:handlers[operation](state,args,now)};
   Object.assign(legacy,state);
  }catch(e){control={status:e.status,error:e.message};}
  assert.equal(control.status,expectedStatus,operation+' legacy status');
  compare(native,control,operation);
  return control.value;
 }
 const bootstrap={requestId:'register',workers:Array.from({length:5},(_,i)=>({label:'Fixture '+i,worker:'/root/lifecycle_'+i}))};
 both('register',{...bootstrap,workers:bootstrap.workers.slice(0,4)},409);
 const {workers:[one,two]}=both('register',bootstrap);
 assert.equal(both('register',bootstrap).duplicate,true);
 both('register',{...bootstrap,requestId:'second-roster'},409);
 const binding=w=>({seatId:w.seatId,runId:w.runId});
 const target=w=>({seatId:w.seatId,slot:w.slot,generation:w.generation});
 const observe=(w,extra={})=>({nativeWorker:w.worker,nativeStatus:'completed',observedAt:now,...extra});
 const life=(name,args,code=200)=>both('life',{name,args},code);
 const question={...binding(one),requestId:'open-closed',action:'open',question:'Archive this question'};
 both('open',question);
 both('close',{...target(one),confirmed:false},409);
 const {close}=both('close',{...target(one),confirmed:true});
 both('close',{...target(one),confirmed:true});
 life('dot.ask-questions',{...binding(one),requestId:'while-closing',action:'poll'});
 const terminalArgs={...binding(one),...target(one),worker:one.worker,requestId:'confirm',closeId:close.closeId,
  evidence:observe(one,{receiptId:null})};
 both('terminal',terminalArgs,409);
 const marking={...binding(one),requestId:'ack-close',closeAck:{closeId:close.closeId,slot:one.slot,generation:one.generation,quiescent:true}};
 const ack=life('dot.report',marking);
 assert.equal(life('dot.report',marking).duplicate,true);
 const confirmed={...terminalArgs,evidence:observe(one,{receiptId:ack.receiptId})};
 both('terminal',confirmed);
 assert.equal(both('terminal',confirmed).duplicate,true);
 both('intents',{});
 const pool={requestId:'register-replacement',replaceSeatId:one.seatId,closeId:close.closeId,slot:one.slot,generation:one.generation,
  workers:[{label:one.label,worker:'/root/new_fixture'}]};
 const {workers:[replacement]}=both('register',pool);
 const ready={...binding(replacement),requestId:'ready',ready:{closeId:close.closeId,replaceSeatId:one.seatId,
  replacesGeneration:one.generation,generation:replacement.generation,slot:replacement.slot,worker:replacement.worker}};
 assert.equal(replacement.slot,one.slot);
 assert.equal(replacement.generation,one.generation+1);
 life('dot.report',ready);
 assert.equal(life('dot.report',ready).duplicate,true);
 both('intents',{});
 both('delete-archive',{...target(replacement),confirmed:true},409);
 both('delete-archive',{...target(one),confirmed:false},409);
 both('delete-archive',{...target(one),confirmed:true});
 assert.equal(both('delete-archive',{...target(one),confirmed:true}).duplicate,true);
 const q=both('open',{...binding(two),requestId:'keep',action:'open',question:'Keep this exact question'});
 both('answer',{seatId:two.seatId,questionId:q.questionId,answer:'saved synthetic answer'});
 const resume={...binding(two),...target(two),worker:two.worker,requestId:'recover',evidence:observe(two)};
 both('recover',resume,409);
 both('stop',{...binding(two),worker:two.worker});
 const {grant}=both('recover',resume);
 assert.equal(grant.generation,two.generation);
 assert.equal(grant.seatId,two.seatId);
 assert.equal(grant.recover.requestId,'keep');
 assert.equal(grant.recover.answerSaved,true);
 assert.equal(both('recover',resume).duplicate,true);
 const resumeAck={...binding(grant),requestId:'resume-ack',resumeAck:{slot:grant.slot,generation:grant.generation,
  worker:grant.worker,resumeId:grant.resumeId}};
 life('dot.report',resumeAck);
 assert.equal(life('dot.report',resumeAck).duplicate,true);
 both('poll',{...binding(two),requestId:'stale-run',action:'poll',questionId:q.questionId},403);
 const result=both('poll',{...binding(grant),requestId:'read-saved',action:'poll',questionId:q.questionId});
 assert.equal(result.answer,'saved synthetic answer');
 console.log('Lifecycle parity: registration/retry, owner Close, terminal proof, same-slot replacement, and same-worker answer recovery pass.');
}finally{fs.rmSync(root,{recursive:true,force:true});}
