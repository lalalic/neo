// Seat retirement and generation fencing. No code here can start a native Dot worker.
export function closeFields(x){
 return {seatId:x.id,slot:x.slot,generation:x.generation,closeId:x.close.id};
}
export function closingReply(x,action){
 return {ok:true,action,status:'closing',answer:null,close:closeFields(x)};
}
export function addSlots(s){
 for(const x of s.seats.filter(x=>x.source==='dot-worker')){
  if(x.slot&&x.generation)continue;
  const prior=s.seats.find(y=>y.id===x.replacementOf);
  if(prior){
   if(!prior.slot)throw Error('Invalid prior seat generation in legacy roster');
   x.slot=prior.slot;x.generation=prior.generation+1;
  }else{
   const used=new Set(s.seats.filter(y=>y!==x&&y.source==='dot-worker'&&!y.replacementOf&&y.slot).map(y=>y.slot));
   const next=[1,2,3,4,5].find(n=>!used.has(n));
   if(!next)throw Error('Legacy roster exceeds five slots');
   x.slot=next;x.generation=1;
  }
 }
 return s;
}
export function closeIntent(x,a,at,{bad,id,settle}){
 if(!shape(a,'confirmed,generation,seatId,slot')||x.slot!==a.slot||x.generation!==a.generation)bad(409,'Seat generation changed; refresh before closing');
 if(a.confirmed!==true)bad(409,'Confirm closing this worker');
 if(x.close)return {ok:true,status:x.state,close:closeFields(x),duplicate:true};
 if(['closed','candidate'].includes(x.state))bad(409,'Only the current worker can be closed');
 x.close={id:id(),requestedAt:at,priorState:x.state};
 x.state='closing';
 const q=settle(x,'closing',null,at);
 if(q)q.result.close=closeFields(x);
 return {ok:true,status:'closing',close:closeFields(x),duplicate:false};
}
const same=(x,v)=>v?.slot===x.slot&&v.generation===x.generation&&v.closeId===x.close?.id;
const shape=(v,fields)=>v&&Object.keys(v).sort().join(',')===fields;
export function acknowledge(x,a,at,{bad,id}){
 const v=a.closeAck;
 if(!shape(a,'closeAck,requestId,runId,seatId')||
    !shape(v,'closeId,generation,quiescent,slot')||!same(x,v)||v.quiescent!==true)
  bad(409,'Exact current close tuple and quiescent confirmation required');
 if(x.close.ack){
  if(x.close.ack.requestId!==a.requestId)bad(409,'Close already acknowledged');
  return {...x.close.ack,duplicate:true};
 }
 if(x.state!=='closing'||x.close.terminal||x.close.workerStoppedAt||['stopped','timed-out'].includes(x.close.priorState))bad(409,'Only a live closing worker can acknowledge');
 const receipt={ok:true,action:'dot.report',status:'close-ack',close:closeFields(x),
  requestId:a.requestId,receiptId:id(),recordedAt:at};
 x.close.ack=receipt;
 return {...receipt,duplicate:false};
}
export function confirmTerminal(x,a,at,{bad,str}){
 if(!shape(a,'closeId,evidence,generation,requestId,runId,seatId,slot,worker')||!same(x,a))bad(409,'Exact retired slot and generation required');
 if(x.run.worker!==a.worker)bad(403,'Wrong terminal worker');
 const provided=a.evidence;
 const e=provided?{nativeWorker:provided.nativeWorker,nativeStatus:provided.nativeStatus,observedAt:provided.observedAt,receiptId:provided.receiptId}:null;
 if(!shape(provided,'nativeStatus,nativeWorker,observedAt,receiptId')||
    e.nativeWorker!==x.run.worker||!['completed','failed','cancelled'].includes(e.nativeStatus)||
    !Number.isSafeInteger(e.observedAt)||(e.observedAt<x.close.requestedAt&&['waiting','starting','working'].includes(x.close.priorState))||
    e.observedAt>at+5000)bad(422,'A verified native terminal observation is required');
 const receipt=e.receiptId===null?null:str(e.receiptId,'receiptId',96);
 if(receipt!==(x.close.ack?.receiptId??null))bad(409,'Terminal evidence disagrees with stored worker acknowledgement');
 if(!x.close.ack&&!x.close.workerStoppedAt&&e.nativeStatus==='completed'&&['waiting','working','starting'].includes(x.close.priorState))
  bad(409,'Active worker completed without acknowledging Close; reconcile its actual stopped disposition');
 if(x.close.terminal){
  const old=x.close.terminal;
  if(old.requestId!==a.requestId||JSON.stringify(old.evidence)!==JSON.stringify(e))bad(409,'Terminal evidence is immutable');
  return {...old,duplicate:true};
 }
 if(x.state!=='closing')bad(409,'Seat is not closing');
 const result={ok:true,status:'replacing',close:closeFields(x),acknowledged:!!x.close.ack,requestId:a.requestId,evidence:e,recordedAt:at};
 x.close.terminal=result;x.state='replacing';
 return {...result,duplicate:false};
}
export function activate(x,retired,a,at,{bad,id,expired}){
 const v=a.ready;
 if(!shape(a,'ready,requestId,runId,seatId')||!shape(v,'closeId,generation,replaceSeatId,replacesGeneration,slot,worker')||
    !retired||retired.id!==v.replaceSeatId||x.replacementOf!==retired.id||retired.close.id!==v.closeId||
    x.slot!==v.slot||x.generation!==v.generation||retired.generation!==v.replacesGeneration||x.run.worker!==v.worker)
  bad(409,'Replacement must report its exact assigned identity and next generation');
 if(x.readyReceipt){
  if(x.readyReceipt.requestId!==a.requestId)bad(409,'Replacement already reported ready');
  return {...x.readyReceipt,duplicate:true};
 }
 if(x.state!=='candidate'||expired(x,at)||x.startBy<=at||retired.state!=='replacing'||retired.candidateSeat!==x.id||!retired.close.terminal)
  bad(409,'Replacement attempt is no longer current');
 retired.state='closed';retired.closedAt=at;retired.replacementSeat=x.id;delete retired.candidateSeat;
 x.state='working';
 x.readyReceipt={ok:true,action:'dot.report',status:'ready',slot:x.slot,generation:x.generation,seatId:x.id,worker:x.run.worker,
  replaceSeatId:retired.id,replacesGeneration:retired.generation,closeId:retired.close.id,requestId:a.requestId,receiptId:id(),recordedAt:at};
 return {...x.readyReceipt,duplicate:false};
}
