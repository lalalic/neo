// Private Dot recovery grant. No browser action, worker creation, or wake.
const canResume=x=>['timed-out','stopped','disconnected'].includes(x.state)&&!x.close;
const validEvidence=(e,x,at)=>e&&e.nativeWorker===x.run.worker&&
 ['completed','failed','cancelled'].includes(e.nativeStatus)&&Number.isSafeInteger(e.observedAt)&&
 e.observedAt>=at-60000&&e.observedAt<=at+5000;
const fields=(v,keys)=>v&&Object.keys(v).sort().join(',')===keys;
const identity=(a,x)=>a.slot===x.slot&&a.generation===x.generation;
const replayable=x=>{
 const q=x.pending;
 const answer=x.messages.findIndex(m=>m.kind==='answer'&&m.questionId===q?.id);
 const hasLaterWork=answer>=0&&x.messages.slice(answer+1).some(m=>m.role==='assistant');
 return q&&(q.status==='waiting'||q.status==='answered'&&!q.pollAck&&!hasLaterWork)?
  {requestId:q.requestId,question:q.question,answerSaved:q.status==='answered'}:null;
};
export function claimResume(x,a,at,{bad,id,digest,runMs}){
 if(x.close||!identity(a,x)||x.run.worker!==a.worker)bad(409,'Exact current non-closed worker required');
 const e=a.evidence;
 if(!fields(a,'evidence,generation,requestId,runId,seatId,slot,worker')||
    !fields(e,'nativeStatus,nativeWorker,observedAt'))
   bad(422,'Actual prior native terminal observation required');
 const signature=digest([a.requestId,e.nativeStatus,e.nativeWorker,e.observedAt]);
 const old=x.resume;
 if(old?.requestId===a.requestId){
  if(old.oldRun!==a.runId||old.signature!==signature)bad(409,'Recovery ID already used with different evidence');
  return {ok:true,grant:old.grant,duplicate:true};
 }
 if(x.run.id!==a.runId)bad(403,'Current worker grant required');
 if(!canResume(x))bad(409,'Never recover a live, recovering or closed worker');
 if(!validEvidence(e,x,at))bad(422,'Fresh actual native terminal observation required');
 const snapshot=replayable(x),run={id:id(),worker:x.run.worker,expiresAt:at+runMs,durable:!!snapshot};
 const t={id:id(),phase:'claimed',requestId:a.requestId,oldRun:x.run.id,newRun:run.id,signature,claimedAt:at};
 x.resume=t;
 x.run=run;x.state='resuming';x.startBy=at+120000;
 t.grant={seatId:x.id,runId:run.id,grantId:id(),worker:run.worker,label:x.label,slot:x.slot,generation:x.generation,
  resumeId:t.id,expiresAt:run.expiresAt,recover:snapshot};
 return {ok:true,grant:t.grant,duplicate:false};
}
export function ackResume(x,a,at,{bad,id}){
 const v=a.resumeAck,t=x.resume;
 if(!t||x.close||!fields(a,'requestId,resumeAck,runId,seatId')||
    !fields(v,'generation,resumeId,slot,worker')||!identity(v,x)||v.resumeId!==t.id||v.worker!==x.run.worker||
    t.newRun!==x.run.id)bad(409,'Exact claimed same-worker resume acknowledgment required');
 if(t.receipt){
  if(t.receipt.requestId!==a.requestId)bad(409,'Resume already acknowledged');
  return {...t.receipt,duplicate:true};
 }
 if(t.phase!=='claimed'||x.state!=='resuming'||x.startBy<=at)bad(409,'Resume claim is no longer current');
 t.phase='acknowledged';x.state='working';
 t.receipt={ok:true,action:'dot.report',status:'resumed',seatId:x.id,slot:x.slot,generation:x.generation,
  resumeId:t.id,worker:x.run.worker,requestId:a.requestId,receiptId:id(),recordedAt:at};
 return {...t.receipt,duplicate:false};
}
export function abandonResume(x){
 if(x.resume?.phase==='claimed')x.resume.phase='ended-before-ack';
}
