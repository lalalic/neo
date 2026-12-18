import assert from 'node:assert/strict';
import {fresh,register,tool,mobileAgents,mobileThread} from './state.mjs';
const state=fresh();
const {workers:[one,two]}=register(state,{requestId:'fixture-init',workers:Array.from({length:5},(_,i)=>({label:'Agent '+i,worker:'/root/mobile_qa_'+i}))});
const agents=mobileAgents(state).agents;
assert.equal(agents.length,5);
assert.ok(!JSON.stringify(agents).includes('worker'));
assert.throws(()=>mobileThread(state,{seatId:one.seatId,slot:2,generation:1}),e=>e.status===409);
function report(worker,n,text){tool(state,'dot.report',{seatId:worker.seatId,runId:worker.runId,requestId:'r-'+n,text});}
report(two,1,'Only on the second seat');
for(let i=0;i<18;i++)report(one,i,'x'.repeat(8000));
const x=mobileThread(state,{seatId:one.seatId,slot:1,generation:1});
assert.equal(x.hasOlder,true);
assert.ok(Buffer.byteLength(JSON.stringify(x))<65536);
assert.ok(!JSON.stringify(x).includes('Only on the second seat'));
assert.equal(mobileThread(state,{seatId:two.seatId,slot:2,generation:1}).messages[0].text,'Only on the second seat');
console.log('PASS: exact seat generation, transcript isolation, summary redaction and bounded history');
