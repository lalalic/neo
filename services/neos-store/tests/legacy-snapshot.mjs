import {legacyModule} from './legacy-release.mjs';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';

const bin=process.argv[2];
assert.ok(bin,'pass the absolute path to neos-store');
const {fresh,register,tool,owner,upgrade,id}=await legacyModule('state.mjs');
const {modelRequest}=await legacyModule('responses.mjs');
const root=fs.mkdtempSync(path.join(os.tmpdir(),'neos-legacy-fixture.'));
fs.chmodSync(root,0o700);
try {
 const now=Date.now(), state=upgrade({version:1,seats:[{
  id:id(), label:'Fictional legacy archive', state:'closed',
  messages:[{id:id(),role:'user',kind:'answer',text:'Fictional archived request',at:new Date(now).toISOString()}],
  questions:[],reports:[],pending:null,
 }]});
 const {workers}=register(state,{requestId:'register-fixture',workers:Array.from({length:5},(_,i)=>({
  label:'Fixture '+(i+1),worker:'/root/fixture_'+(i+1)
 }))},now);
 const a=workers[0], b=workers[4];
 const run=w=>({seatId:w.seatId,runId:w.runId});
 const target=w=>({seatId:w.seatId,slot:w.slot,generation:w.generation});
 const one=tool(state,'dot.ask-questions',{...run(a),requestId:'open-fixture',action:'open',question:'要保存哪一个测试结果？'},now);
 owner(state,'steer',{...target(a),requestId:'fixture-direction',text:'Fixture direction'});
 owner(state,'answer',{seatId:a.seatId,questionId:one.questionId,answer:'Keep the synthetic result'});
 const batch=tool(state,'dot.ask-questions',{...run(a),requestId:'poll-fixture',action:'poll',questionId:one.questionId},now);
 tool(state,'dot.ask-questions',{...run(a),requestId:'ack-fixture',action:'ack',questionId:one.questionId,
  steerIds:batch.steers.map(d=>d.id)},now);
 tool(state,'dot.report',{...run(a),requestId:'report-fixture',text:'Kept the result.',title:'Fixture'},now);
 for(const w of workers)tool(state,'dot.ask-questions',{...run(w),requestId:'ask-again',action:'open',question:'Next?'},now);
 owner(state,'mode',{...target(b),mode:'api'});
 tool(state,'dot.ask-questions',{...run(b),requestId:'api-ready',action:'api-poll'},now);
 modelRequest(state,{action:'create',key:'fixture-api',body:{model:'neo/dots',input:'Fictional API input'}},now);
 const {job}=tool(state,'dot.ask-questions',{...run(b),requestId:'api-lease',action:'api-poll'},now);
 assert.equal(job.input,'Fictional API input');
 const source=path.join(root,'history.json'), db=path.join(root,'history.db'), data=JSON.stringify(state);
 fs.writeFileSync(source,data,{mode:0o600});
 function call(args){
  const p=spawnSync(bin,args,{encoding:'utf8'});
  assert.equal(p.status,0,p.stderr);
  return JSON.parse(p.stdout);
 }
 assert.deepEqual(call(['check',source]),{status:'validated',schemaVersion:1,
  counts:{seats:6,messages:10,questions:6,directions:1,reports:1,api_responses:1}});
 assert.equal(call(['import',source,db]).status,'imported');
 assert.equal(call(['import',source,db]).status,'already_imported');
 assert.equal(fs.readFileSync(source,'utf8'),data);
 console.log('Legacy writer compatibility: five seats, archive, acknowledged steer, pending questions, API lease, exact round-trip, idempotence.');
} finally { fs.rmSync(root,{recursive:true,force:true}); }
