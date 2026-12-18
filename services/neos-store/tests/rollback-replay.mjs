import assert from 'node:assert/strict';
import {spawn, spawnSync} from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import {once} from 'node:events';
import {fileURLToPath} from 'node:url';
import {setTimeout} from 'node:timers/promises';
import {fresh, register} from '../../personal-seats/live/state.mjs';

const [store, fixture, nodeBaseline]=process.argv.slice(2);
assert.ok(store&&fixture,'pass paths to neos-store and chat-parity');
const root=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'neos-rollback.')));
let server;
const run=(bin,args,input)=>{
 const result=spawnSync(bin,args,{input,encoding:'utf8'});
 assert.equal(result.status,0,result.stderr);
 return JSON.parse(result.stdout);
};
try{
 const restoredDir=path.join(root,'rollback');
 fs.mkdirSync(restoredDir,{mode:0o700});
 const history=path.join(restoredDir,'history.json');
 const source=path.join(root,'source.json'),db=path.join(root,'synthetic-parity.db');
 const state=fresh(), at=Date.now();
 const {workers:[w]}=register(state,{requestId:'seed',workers:Array.from({length:5},(_,i)=>({
  label:'Fictional seat '+i,worker:'/root/synthetic_'+i
 }))},at);
 fs.writeFileSync(source,JSON.stringify(state),{mode:0o600});
 run(store,['import',source,db]);
 const target={seatId:w.seatId,runId:w.runId};
 const write=(operation,args)=>run(fixture,[db],JSON.stringify({operation,at,args})+'\n').value;
 const report={...target,requestId:'rust-report',text:'Preserve the synthetic Rust report'};
 const added=write('report',report);
 assert.ok(added.receiptId);
 const q=write('open',{...target,requestId:'rust-question',action:'open',question:'Synthetic question'});
 assert.ok(q.questionId);
 write('answer',{seatId:w.seatId,questionId:q.questionId,answer:'Answer committed in SQLite'});
 assert.equal(run(store,['export',db,history]).status,'exported');
 const preserved=fs.readFileSync(history);
 assert.equal(fs.statSync(history).mode&0o777,0o600);
 const expected=JSON.parse(preserved);
 assert.equal(expected.seats[0].questions[0].id,q.questionId);
 assert.equal(expected.seats[0].reports[0].receipt.receiptId,added.receiptId);
 assert.notEqual(spawnSync(store,['export',db,history]).status,0);
 assert.deepEqual(fs.readFileSync(history),preserved);
 const symlink=path.join(root,'link.db');
 fs.symlinkSync(db,symlink);
 const untouched=path.join(root,'must-not-exist.json');
 assert.notEqual(spawnSync(store,['export',symlink,untouched]).status,0);
 assert.equal(fs.existsSync(untouched),false);
 const listener=net.createServer().listen(0,'127.0.0.1');
 await once(listener,'listening');
 const {port}=listener.address();
 await new Promise((resolve,reject)=>listener.close(e=>e?reject(e):resolve()));
 const origin='http://127.0.0.1:'+port;
 server=spawn(process.execPath,[nodeBaseline??fileURLToPath(new URL('../../personal-seats/live/server.mjs',import.meta.url)),restoredDir,String(port)],{stdio:'ignore'});
 for(let i=0;i<75;i++){
  assert.equal(server.exitCode,null,'isolated rollback Node server could not start');
  try{await fetch(origin,{signal:AbortSignal.timeout(300)});break;}catch(e){if(i===74)throw e;}
  await setTimeout(40);
 }
 const bridge=fs.readFileSync(path.join(restoredDir,'bridge.key'),'utf8');
 const tool=async(name,args)=>{
  const res=await fetch(origin+'/private/tool',{method:'POST',headers:{
   authorization:'Dot '+bridge,'content-type':'application/json'
  },body:JSON.stringify({name,arguments:args}),signal:AbortSignal.timeout(2000)});
  assert.equal(res.status,200,await res.clone().text());
  return res.json();
 };
 const replay=await tool('dot.report',report);
 assert.equal(replay.receiptId,added.receiptId);
 assert.equal(replay.duplicate,true);
 const answer=await tool('dot.ask-questions',{...target,requestId:'node-poll',action:'poll',questionId:q.questionId});
 assert.equal(answer.answer,'Answer committed in SQLite');
 const accepted=await tool('dot.ask-questions',{...target,requestId:'node-ack',action:'ack',questionId:q.questionId,steerIds:[]});
 assert.equal(accepted.questionId,q.questionId);
 const after=JSON.parse(fs.readFileSync(history));
 assert.equal(after.seats[0].messages.filter(m=>m.text===report.text).length,1);
 assert.equal(after.seats[0].questions[0].pollAck.requestId,'node-ack');
 console.log('Confirmed SQLite writes, exact receipt replay, and a durable answer ACK in the restored legacy server.');
}finally{
 if(server&&server.exitCode===null&&server.signalCode===null){
  const done=once(server,'exit');
  server.kill('SIGTERM');
  await done;
 }
 fs.rmSync(root,{force:true,recursive:true});
}
