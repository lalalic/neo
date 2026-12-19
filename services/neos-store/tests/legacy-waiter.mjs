import {legacyModule,legacyServer} from './legacy-release.mjs';
import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {once} from 'node:events';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import {setTimeout} from 'node:timers/promises';

const [store,native,legacyPath]=process.argv.slice(2);
const legacy=legacyServer(legacyPath);
assert.ok(store&&native&&legacy);
const {fresh,register,tool:legacyTool}=await legacyModule('state.mjs', legacy);
const tmp=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'neos-legacy-questions.')));
const kids=new Set();
const bridge='3'.repeat(48),key='4'.repeat(48);
async function stop(child){
 if(child.exitCode===null&&child.signalCode===null){
  const done=once(child,'exit');child.kill('SIGTERM');await done;
 }
 kids.delete(child);
}
async function isolated(mode, suffix='', prepare=()=>{}) {
 const state=path.join(tmp,mode+suffix);
 fs.mkdirSync(state,{mode:0o700});
 fs.mkdirSync(path.join(state,'uploads'),{mode:0o700});
 fs.writeFileSync(path.join(state,'owner.key'),key,{mode:0o600});
 fs.writeFileSync(path.join(state,'bridge.key'),bridge,{mode:0o600});
 const ledger=fresh();
 const {workers}=register(ledger,{requestId:'seed',workers:Array.from({length:5},(_,i)=>({
   label:'Fictional worker '+i,worker:'/root/fiction_'+i
 }))},Date.now());
 prepare(ledger,workers);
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
 const get=async(route,auth)=>fetch(origin+route,{headers:{authorization:auth},signal:AbortSignal.timeout(2500)});
 const post=async(route,body,auth,signal=AbortSignal.timeout(4000))=>fetch(origin+route,{
  method:'POST',signal,headers:{'content-type':'application/json',...(auth?.startsWith('Dot ')?{authorization:auth}:{origin,...(auth?{authorization:auth}:{})})},
  body:JSON.stringify(body)
 });
 const rawWait=async(args)=>{
  const socket=net.createConnection({port,host:'127.0.0.1'});
  await once(socket,'connect');
  const bytes=JSON.stringify({name:'dot.ask-questions',arguments:args});
  socket.write('POST /private/tool HTTP/1.1\r\nHost: 127.0.0.1:'+port+
   '\r\nContent-Type: application/json\r\nContent-Length: '+Buffer.byteLength(bytes)+
   '\r\nAuthorization: Dot '+bridge+'\r\n\r\n'+bytes);
  return socket;
 };
 const tool=(args)=>post('/private/tool',{name:'dot.ask-questions',arguments:args},'Dot '+bridge);
 const login=async()=>{
  const r=await post('/owner/login',{key});
  assert.equal(r.status,200);
  return 'Seat '+(await r.json()).session;
 };
 const body=async(r,code=200)=>{assert.equal(r.status,code,await r.clone().text());return r.json();};
 const snapshot=async(a)=>(await body(await get('/owner/state',a))).seats;
 const ownerState=async(a,seatId)=>(await snapshot(a)).find(s=>s.id===seatId);
 const waitVisible=async(auth,seatId)=>{
  for(let i=0;i<45;i++){
   const seat=await ownerState(auth,seatId);
   if(seat?.pending?.id)return seat.pending.id;
   if(seat?.pending?.questionId)return seat.pending.questionId;
   await setTimeout(30);
  }
  assert.fail('open question not visible');
 };
 return {workers,start,post,tool,rawWait,login,body,waitVisible,ownerState,snapshot};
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

async function compareRestartView(mode){
 let fixedId;
 const s=await isolated(mode,'-sweep',(ledger,workers)=>{
  const [x,y,z,w]=ledger.seats,now=Date.now();
  x.startBy=now-100;
  y.state='resuming';
  y.startBy=now-100;
  y.resume={phase:'claimed'};
  z.state='working';
  z.run.durable=true;
  const worker=workers[3];
  const opened=legacyTool(ledger,'dot.ask-questions',{
   seatId:worker.seatId,runId:worker.runId,requestId:'restart-fixed',question:'Do not expire this pending question',action:'open'
  },now);
  fixedId=opened.questionId;
  w.run.durable=false;
  w.run.expiresAt=now-100;
 });
 const child=await s.start();
 const auth=await s.login();
 const visible=await s.snapshot(auth);
 const paths=s.workers.slice(0,4).map(w=>visible.find(x=>x.id===w.seatId));
 assert.equal(paths[3].pending.id??paths[3].pending.questionId,fixedId);
 const result=paths.map(x=>x.state);
 const pendingWorker=s.workers[3];
 const resumed=await s.body(await s.tool({
  seatId:pendingWorker.seatId,runId:pendingWorker.runId,requestId:'old-poll',action:'poll',questionId:fixedId
 }));
 assert.equal(resumed.questionId,fixedId);
 assert.equal(resumed.status,'pending');
 await stop(child);
 return result;
}
async function silentAbort(mode){
 const s=await isolated(mode,'-socket-drop');
 const child=await s.start();
 const auth=await s.login();
 const w=s.workers[0];
 const args={seatId:w.seatId,runId:w.runId,question:'A pending question should survive a lost transport',requestId:'raw-disconnect'};
 let socket;
 try{
  socket=await s.rawWait(args);
  const id=await s.waitVisible(auth,w.seatId);
  assert.equal((await s.ownerState(auth,w.seatId)).state,'waiting');
  socket.destroy();
  for(let i=0;i<50;i++){
   if((await s.ownerState(auth,w.seatId)).state==='disconnected')break;
   await setTimeout(20);
  }
  const detached=await s.ownerState(auth,w.seatId);
  assert.equal(detached.state,'disconnected');
  assert.equal(detached.pending.id??detached.pending.questionId,id);
  await s.body(await s.post('/owner/answer',{seatId:w.seatId,questionId:id,answer:'Saved during transport loss'},auth));
  const result=await s.body(await s.tool(args));
  assert.equal(result.replayed,true);
  assert.equal(result.questionId,id);
  assert.equal(result.answer,'Saved during transport loss');
  const view=await s.ownerState(auth,w.seatId);
  assert.equal(view.messages.filter(m=>m.text===args.question).length,1);
  assert.equal(view.messages.filter(m=>m.text===result.answer).length,1);
 }finally{
  socket?.destroy();
  await stop(child);
 }
}

try{
 const before=await scenario('node');
 const after=await scenario('rust');
 assert.deepEqual(after,before);
 await restartDuringWait();
 const states=await compareRestartView('node');
 assert.deepEqual(states,['stopped','stopped','disconnected','disconnected']);
 assert.deepEqual(await compareRestartView('rust'),states);
 await silentAbort('node');
 await silentAbort('rust');
 console.log('Legacy waiter parity verified against installed Node: concurrent waits, preserved wait hint, duplicate rejection, reverse answers, real socket disconnect, and replay.');
}finally{
 for(const child of kids)await stop(child);
 fs.rmSync(tmp,{force:true,recursive:true});
}
