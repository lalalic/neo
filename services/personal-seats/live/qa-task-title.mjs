import assert from 'node:assert/strict';
import {fresh,register,reconnect,owner,terminal,tool,publicState} from './state.mjs';

const s=fresh();
const {workers:[old]}=register(s,{requestId:'init',workers:Array.from({length:5},(_,i)=>({label:'Agent '+(i+1),worker:'/root/qa_'+i}))});
const {seatId,runId}=old;
const report=(fields,scope={seatId,runId})=>tool(s,'dot.report',{...scope,...fields});
const cur=()=>publicState(s).seats[0];
const fails=(fn,status)=>assert.throws(fn,e=>e.status===status);
assert.equal(cur().title,null);
const start=report({requestId:'title',title:'  Fix  renderer  '});
assert.equal(start.title,'Fix renderer');
assert.equal(cur().messages.length,0);
assert.equal(cur().title,'Fix renderer');
const oldText=report({requestId:'old-client',text:'Still compatible'});
assert.equal(report({requestId:'old-client',text:'Still compatible'}).receiptId,oldText.receiptId);
const updated=report({requestId:'both',title:'Verify renderer',text:'Tests running'});
assert.equal(cur().messages.at(-1).role,'assistant');
assert.equal(cur().title,'Verify renderer');
assert.equal(report({requestId:'title',title:'Fix renderer'}).receiptId,start.receiptId);
assert.equal(cur().title,'Verify renderer'); // Retry must not overwrite later task.
fails(()=>report({requestId:'both',title:'Different',text:'Tests running'}),409);
fails(()=>report({requestId:'both',title:'Verify renderer'}),409);
for(const title of ['','  ','a\nb','a\u2028b','<em>bad</em>','a'.repeat(81)])fails(()=>report({requestId:'invalid',title}),422);
fails(()=>report({requestId:'stale',title:'Irrelevant'},{seatId,runId:'a'.repeat(48)}),403);
assert.equal(publicState(reconnect(JSON.parse(JSON.stringify(s)))).seats[0].title,'Verify renderer');
const close=owner(s,'close',{seatId,slot:1,generation:1,confirmed:true}).close;
fails(()=>report({requestId:'bad-ack',title:'No',closeAck:{...close,quiescent:true}}),409);
const ack=report({requestId:'ack',closeAck:{slot:1,generation:1,closeId:close.closeId,quiescent:true}});
terminal(s,{seatId,runId,slot:1,generation:1,closeId:close.closeId,requestId:'terminal',worker:old.worker,
 evidence:{nativeWorker:old.worker,nativeStatus:'completed',receiptId:ack.receiptId,observedAt:Date.now()}});
const {workers:[replacement]}=register(s,{requestId:'replace',slot:1,generation:1,replaceSeatId:seatId,closeId:close.closeId,
 workers:[{label:'Agent 1',worker:'/root/qa_replacement'}]});
const {seatId:newId,runId:newRun}=replacement;
report({requestId:'ready',ready:{slot:1,generation:2,closeId:close.closeId,replaceSeatId:seatId,replacesGeneration:1,worker:replacement.worker}},
 {seatId:newId,runId:newRun});
assert.equal(cur().title,null);
assert.equal(publicState(s).archive[0].title,'Verify renderer');
assert.equal(cur().label,'Agent 1');
fails(()=>report({requestId:'retired',title:'Do not overwrite'}),409);
assert.equal(updated.title,'Verify renderer');
console.log('PASS: title normalization, no bubble, legacy report, idempotency/conflict, stale grant, reconnect and replacement/archive isolation');
