import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {once} from 'node:events';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import {setTimeout} from 'node:timers/promises';
import {fresh,register} from '../../personal-seats/live/state.mjs';

const [store,native,legacy]=process.argv.slice(2);
assert.ok(store&&native&&legacy);
const tmp=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'neos-legacy-questions.')));
const kids=new Set();
const bridge='3'.repeat(48),key='4'.repeat(48);
async function stop(child){
 if(child.exitCode===null&&child.signalCode===null){
  const done=once(child,'exit');child.kill('SIGTERM');await done;
 }
 kids.delete(child);
}
async function isolated(mode, suffix='') {
 const state=path.join(tmp,mode+suffix);
 fs.mkdirSync(state,{mode:0o700});
 fs.mkdirSync(path.join(state,'uploads'),{mode:0o700});
 fs.writeFileSync(path.join(state,'owner.key'),key,{mode:0o600});
 fs.writeFileSync(path.join(state,'bridge.key'),bridge,{mode:0o600});
 const ledger=fresh();
 const {workers}=register(ledger,{requestId:'seed',workers:Array.from({length:5},(_,i)=>({
   label:'Fictional worker '+i,worker:'/root/fiction_'+i
 }))},Date.now());
 const json=path.join(state,'history.json');
 fs.writeFileSync(json,JSON.stringify(ledger),{mode:0o600});
 if(mode==='rust'){
  const r=spawnSync(store,['import',json,path.join(state,'neos.db')],{encoding:'utf8'});
  assert.equal(r.status,0,r.stderr);
 }
 const l=net.createServer().listen(0,'127.0.0.1');
 await once(l,'listening');
 const {port}=l.address();
 await new Promise((ok,fail)=>l.close(e=>e?fail(e):ok()));
 const origin='http://127.0.0.1:'+port;
 const start=async()=>{
  const child=mode==='rust'?spawn(native,[state,String(port)],{stdio:'ignore'})
   :spawn(process.execPath,[legacy,state,String(port)],{stdio:'ignore'});
  kids.add(child);
  for(let i=0;i<80;i++){
   assert.equal(child.exitCode,null,'candidate failed to start');
   try{if((await fetch(origin+'/health',{signal:AbortSignal.timeout(300)})).ok)return child;}catch{}
   await setTimeout(35);
  }
  assert.fail('service did not start');
 };
 const get=async(route,auth)=>fetch(origin+route,{headers:{authorization:auth},signal:AbortSignal.timeout(1000)});
 const post=async(route,body,auth,signal=AbortSignal.timeout(4000))=>fetch(origin+route,{
  method:'POST',signal,headers:{'content-type':'application/json',...(auth?.startsWith('Dot ')?{authorization:auth}:{origin,...(auth?{authorization:auth}:{})})},
  body:JSON.stringify(body)
 });
 const tool=(args)=>post('/private/tool',{name:'dot.ask-questions',arguments:args},'Dot '+bridge);
 const login=async()=>{
  const r=await post('/owner/login',{key});
  assert.equal(r.status,200);
  return 'Seat '+(await r.json()).session;
 };
 const body=async(r,code=200)=>{assert.equal(r.status,code,await r.clone().text());return r.json();};
 const ownerState=async(a,seatId)=>(await body(await get('/owner/state',a))).seats.find(s=>s.id===seatId);
 const waitVisible=async(auth,seatId)=>{
  for(let i=0;i<45;i++){
   const seat=await ownerState(auth,seatId);
   if(seat?.pending?.id)return seat.pending.id;
   if(seat?.pending?.questionId)return seat.pending.questionId;
   await setTimeout(30);
  }
  assert.fail('open question not visible');
 };
 return {workers,start,post,tool,login,body,waitVisible,ownerState};
}
async function scenario(mode){
 const s=await isolated(mode);
 const child=await s.start();
 const auth=await s.login();
 const [w,v]=s.workers;
 const first={seatId:w.seatId,runId:w.runId,question:'Fictional old worker question?',requestId:'q1',waitMs:1000};
 const second={seatId:v.seatId,runId:v.runId,question:'Second independent old worker question?',requestId:'q2'};
 await s.body(await s.tool({...first,waitMs:999}),422);
 let settled=false;
 const q1=s.tool(first).then(r=>{settled=true;return r;});
 const id1=await s.waitVisible(auth,w.seatId);
 const q2=s.tool(second);
 const id2=await s.waitVisible(auth,v.seatId);
 const conflict=await s.body(await s.tool(first),409);
 assert.equal(conflict.error,'Original question call is still waiting');
 await setTimeout(1100);
 assert.equal(settled,false,'a transport hint must not expire the question');
 const a2=await s.body(await s.post('/owner/answer',{seatId:v.seatId,questionId:id2,answer:'Second first'},auth));
 const reply2=await s.body(await q2);
 const a1=await s.body(await s.post('/owner/answer',{seatId:w.seatId,questionId:id1,answer:'First second'},auth));
 const reply1=await s.body(await q1);
 const replay=await s.body(await s.tool(first));
 const keys=Object.keys(reply1).sort();
 assert.equal(reply1.questionId,id1);
 assert.equal(reply2.questionId,id2);
 assert.equal(replay.questionId,id1);
 assert.equal(replay.replayed,true);
 assert.equal(replay.answer,'First second');
 const view=await s.ownerState(auth,w.seatId);
 await stop(child);
 return {keys,answers:[reply1.answer,reply2.answer],state:view.state,ownerReplyKeys:Object.keys(a1).sort(),
  steer:[a1.canSteer,a2.canSteer]};
}
async function restartDuringWait(){
 const s=await isolated('rust','-restart');
 const w=s.workers[0];
 const first=await s.start();
 const auth=await s.login();
 const args={seatId:w.seatId,runId:w.runId,question:'Keep the open legacy question during restart?',requestId:'restart-question'};
 const waiting=s.tool(args);
 const id=await s.waitVisible(auth,w.seatId);
 await stop(first);
 const detached=await s.body(await waiting);
 assert.equal(detached.status,'disconnected');
 assert.equal(detached.questionId,id);
 assert.equal(detached.persisted,true);
 const next=await s.start();
 const currentAuth=await s.login();
 assert.equal(await s.waitVisible(currentAuth,w.seatId),id);
 const resumed=s.tool(args);
 await s.body(await s.post('/owner/answer',{seatId:w.seatId,questionId:id,answer:'Returned after clean restart'},currentAuth));
 const answer=await s.body(await resumed);
 assert.equal(answer.questionId,id);
 assert.equal(answer.answer,'Returned after clean restart');
 await stop(next);
}

try{
 const before=await scenario('node');
 const after=await scenario('rust');
 assert.deepEqual(after,before);
 await restartDuringWait();
 console.log('Legacy waiter parity verified against installed Node: concurrent waits, preserved wait hint, duplicate rejection, reverse answers and replay.');
}finally{
 for(const child of kids)await stop(child);
 fs.rmSync(tmp,{force:true,recursive:true});
}
