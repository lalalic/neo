import {legacyModule} from './legacy-release.mjs';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';

const [importer,fixture]=process.argv.slice(2);
assert.ok(importer&&fixture,'pass binary paths for neos-store and chat-parity');
const {fresh,register,tool,owner}=await legacyModule('state.mjs');
const root=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'neos-chat-parity.')));
fs.chmodSync(root,0o700);
const cmd=(bin,args,input)=>{
 const p=spawnSync(bin,args,{input,encoding:'utf8'});
 assert.equal(p.status,0,p.stderr);
 return p.stdout.trim().split('\n').map(s=>JSON.parse(s));
};
function canonical(v){
 if(Array.isArray(v))return v.map(canonical);
 if(v&&typeof v==='object')return Object.fromEntries(Object.entries(v).map(([k,x])=>[k,
  k==='receiptId'&&typeof x==='string'&&/^[a-f0-9]{48}$/.test(x)?'<receipt>':canonical(x)]));
 return v;
}
try{
 const now=Date.now(), state=fresh();
 const {workers:[w]}=register(state,{requestId:'register',workers:Array.from({length:5},(_,i)=>({
  label:'Synthetic agent '+i,worker:'/root/test_agent_'+i
 }))},now);
 const binding={seatId:w.seatId,runId:w.runId};
 const target={seatId:w.seatId,slot:w.slot,generation:w.generation};
 const {questionId}=tool(state,'dot.ask-questions',{...binding,requestId:'open',action:'open',question:'Synthetic question'},now);
 const a=owner(state,'steer',{...target,requestId:'steer-one',text:'first'});
 const b=owner(state,'steer',{...target,requestId:'steer-two',text:'second'});
 owner(state,'answer',{seatId:w.seatId,questionId,answer:'Synthetic answer'});
 // Import a fresh pre-poll snapshot. Neither backend has delivered the batch.
 const source=path.join(root,'history.json'),dest=path.join(root,'synthetic-parity.db');
 fs.writeFileSync(source,JSON.stringify(state),{mode:0o600});
 assert.equal(cmd(importer,['import',source,dest])[0].status,'imported');
 const req=(operation,props,at)=>({operation,args:{...binding,...props},at});
 const cases=[
  req('ack',{action:'ack',requestId:'early',questionId,steerIds:[a.steerId,b.steerId]},now+1),
  req('poll',{action:'poll',requestId:'poll',questionId},now+2),
  req('ack',{action:'ack',requestId:'bad-order',questionId,steerIds:[b.steerId,a.steerId]},now+3),
  req('ack',{action:'ack',requestId:'ack',questionId,steerIds:[a.steerId,b.steerId]},now+4),
  req('ack',{action:'ack',requestId:'ack',questionId,steerIds:[a.steerId,b.steerId]},now+5),
  req('poll',{action:'poll',requestId:'poll-after',questionId},now+6),
  req('report',{requestId:'title',title:'  Cafe\u0301  test  '},now+7),
  req('report',{requestId:'title',title:'  Cafe\u0301  test  '},now+8),
  req('report',{requestId:'title',title:'different'},now+9),
  req('report',{requestId:'final',text:' Task complete. '},now+10),
  req('report',{requestId:'forged',runId:'a'.repeat(48),text:'Should not be accepted'},now+11),
  req('open',{action:'open',requestId:'open',question:'Synthetic question'},now+12),
 ];
 const legacy=cases.map(({operation,args,at})=>{
  try{return {status:200,value:tool(state,operation==='report'?'dot.report':'dot.ask-questions',args,at)};}
  catch(e){return {status:e.status,error:e.message};}
 });
 const native=cmd(fixture,[dest],cases.map(row=>JSON.stringify(row)).join('\n')+'\n');
 assert.deepEqual(native.map(canonical),legacy.map(canonical));
 assert.equal(native[3].value.receiptId,native[4].value.receiptId);
 assert.equal(native[6].value.receiptId,native[7].value.receiptId);

 const nativeOne=payload=>cmd(fixture,[dest],JSON.stringify(payload)+'\n')[0];
 const openNext=req('open',{action:'open',requestId:'second-open',question:'Follow-up?'},now+20);
 const nativeOpen=nativeOne(openNext);
 const legacyOpen=tool(state,'dot.ask-questions',openNext.args,openNext.at);
 assert.equal(nativeOpen.value.status,'pending');
 assert.equal(legacyOpen.status,'pending');
 const nativeQuestion=nativeOpen.value.questionId, legacyQuestion=legacyOpen.questionId;
 const nextAnswer=id=>({seatId:w.seatId,questionId:id,answer:'  Continue with this answer  '});
 for(let i=0;i<2;i++){
  const at=now+21+i;
  const dbAnswer=nativeOne({operation:'answer',at,args:nextAnswer(nativeQuestion)});
  assert.deepEqual(dbAnswer,{status:200,value:owner(state,'answer',nextAnswer(legacyQuestion))});
 }
 const nextSteer={...target,requestId:'after-answer',text:'  Extra direction  '};
 const stale=nativeOne({operation:'steer',at:now+23,args:{...nextSteer,generation:9}});
 assert.equal(stale.status,409);
 let nativeDirection,legacyDirection;
 for(let i=0;i<2;i++){
  const dbSteer=nativeOne({operation:'steer',at:now+24+i,args:nextSteer});
  const legacySteer=owner(state,'steer',nextSteer);
  assert.equal(dbSteer.value.duplicate,legacySteer.duplicate);
  if(i===0){nativeDirection=dbSteer.value.steerId;legacyDirection=legacySteer.steerId;}
  else assert.equal(dbSteer.value.steerId,nativeDirection);
 }
 const pollNext=id=>({action:'poll',requestId:'second-poll',questionId:id});
 const actual=nativeOne(req('poll',pollNext(nativeQuestion),now+26));
 const oldPoll=tool(state,'dot.ask-questions',req('poll',pollNext(legacyQuestion),now+26).args,now+26);
 assert.equal(actual.value.answer,oldPoll.answer);
 assert.deepEqual(actual.value.steers,[{...oldPoll.steers[0],id:nativeDirection}]);
 assert.equal(oldPoll.steers[0].id,legacyDirection);
 console.log('Owner parity: duplicate answer and steer, stale generation, and prompt delivery agree.');
 console.log('Native worker parity: '+cases.length+' exact valid, retry, and rejected operations match the legacy contract.');
}finally{fs.rmSync(root,{recursive:true,force:true});}
