import {apiBadge,apiSeatHistory,modeControl,reportAPI,switchMode,workerPoll} from './responses.mjs';
import {publicFiles} from './attachments.mjs';
import {randomBytes,createHash} from 'node:crypto';
import {acknowledge,activate,addSlots,closeFields,closeIntent,closingReply,confirmTerminal} from './lifecycle.mjs';
import {abandonResume,ackResume,claimResume} from './resume.mjs';
export const id=()=>randomBytes(24).toString('hex');
export const fresh=()=>({version:2,seats:[]});
const expired=(x,at)=>!x.run?.durable&&x.run?.expiresAt<=at;
const cap=5, maxEntries=500, runMs=30*60*1000;
const digest=x=>createHash('sha256').update(JSON.stringify(x)).digest('hex');
export class AppError extends Error{constructor(status,message){super(message);this.status=status;}}
const bad=(s,m)=>{throw new AppError(s,m);};
const str=(x,name,n)=>{
 if(typeof x!=='string'||!x.trim()||Buffer.byteLength(x)>n)bad(422,'Invalid '+name);
 return x.trim();
};
function validId(x,name){
 if(!/^[a-f0-9]{48}$/.test(x??''))bad(422,'Invalid '+name);
 return x;
}
function requestId(x){
 if(!/^[A-Za-z0-9_-]{1,96}$/.test(x??''))bad(422,'Invalid requestId');
 return x;
}
const active=x=>x.source==='dot-worker'&&!['closed','candidate','failed-candidate'].includes(x.state);
function reportTitle(value){
 if(typeof value!=='string'||value.length>240||/[\x00-\x1f\x7f-\x9f\u2028\u2029\u202a-\u202e\u2066-\u2069<>]/u.test(value))bad(422,'Title must be a single plain-text line');
 const title=value.normalize('NFC').trim().replace(/ +/g,' ');
 if(!title||[...title].length>80)bad(422,'Title must contain 1–80 characters');
 return title;
}
const helpers={bad,id,settle,str,expired,digest,runMs};
const canSteer=x=>x.mode!=='api'&&!x.close&&x.pending?.status!=='waiting'&&
 (x.state==='working'||(x.state==='waiting'&&x.pending?.status==='answered'));
const archivable=x=>!active(x)&&!['candidate','failed-candidate'].includes(x.state);
function ownerProgress(x){
 const lastUser=x.messages.findLastIndex(m=>m.role==='user');
 if(lastUser<0)return null;
 const m=x.messages[lastUser];
 const q=m.questionId&&x.questions?.find(v=>v.id===m.questionId);
 const steer=m.steerId&&x.steers?.find(v=>v.id===m.steerId);
 if(!q&&!steer)return null;
 const received=!!(steer?.ack||q?.pollAck||(!q?.polling&&q?.deliveredAt));
 const delivered=!!(q?.steerBatch||steer?.deliveredAt||q?.deliveredAt);
 if(received&&x.messages.slice(lastUser+1).some(v=>v.role==='assistant'))return null;
 if(['starting','resuming','disconnected','stopped','timed-out'].includes(x.state))return 'offline';
 if(received&&x.state==='working')return 'working';
 if(received||delivered)return 'delivered';
 return 'queued';
}
export function archivedFiles(x){
 if(!x||!archivable(x))return [];
 const entries=[...(x.messages??[]),...(x.steers??[]),...(x.questions??[]).map(q=>q.result??{}),...(x.pending?.result?[x.pending.result]:[])];
 const batches=(x.questions??[]).flatMap(q=>q.steerBatch??[]);
 return [...new Map([...entries,...batches].flatMap(e=>e.files??[]).filter(f=>typeof f.localPath==='string').map(f=>[f.localPath,f])).values()];
}
function transcript(x){
 const notReceived=new Set((x.steers??[]).filter(v=>!v.ack).map(v=>v.id));
 return x.messages.filter(m=>!m.steerId||!notReceived.has(m.steerId));
}
const visible=x=>({id:x.id,label:x.label,title:x.title??null,state:x.state,slot:x.slot??null,generation:x.generation??null,messages:transcript(x).map(m=>({...m,...(m.files?{files:publicFiles(m.files)}:{})})),
 steerQueue:(x.steers??[]).filter(v=>!v.ack&&!v.removedAt).map(v=>({id:v.id,text:v.text,inFlight:!!v.deliveredAt||!!x.pending?.continueSteerIds?.includes(v.id),files:publicFiles(v.files)})),

 canSteer:canSteer(x),canContinueDirections:x.mode!=='api'&&!x.close&&x.pending?.polling===true&&x.pending.status==='waiting',ownerProgress:ownerProgress(x),
 pending:x.pending?.status==='waiting'?{id:x.pending.id,question:x.pending.question}:null});
export const publicState=s=>({capacity:cap,seats:s.seats.filter(active).sort((a,b)=>a.slot-b.slot).map(x=>({...visible(x),...apiBadge(s,x),
  ...(x.mode==='api'?{messages:[],pending:null,steerQueue:[],canSteer:false,ownerProgress:null,apiHistory:apiSeatHistory(s,x)}:{})})),
 archive:s.seats.filter(x=>archivable(x)&&!x.archiveDeletedAt).map(x=>({...visible(x),state:'archived',pending:null,steerQueue:[],canSteer:false,ownerProgress:null}))});
const mobileSeat=x=>({id:x.id,slot:x.slot,generation:x.generation,title:x.title??x.label,state:x.state});
export function mobileAgents(s){
 return {agents:s.seats.filter(x=>active(x)&&x.mode!=='api').sort((a,b)=>a.slot-b.slot).map(mobileSeat)};
}
export function mobileThread(s,a){
 if(Object.keys(a).sort().join(',')!=='generation,seatId,slot')bad(422,'Expected exact Dots seat tuple');
 const x=seat(s,a.seatId);
 if(!active(x)||x.mode==='api'||x.slot!==a.slot||x.generation!==a.generation)bad(409,'Dots seat changed; choose it again');
 const pending=x.pending?.status==='waiting'?{id:x.pending.id,question:x.pending.question}:null;
 const history=transcript(x),messages=[];let bytes=0;
 for(let i=history.length-1;i>=0&&messages.length<60;i--){
  const {id,role,kind,text,at}=history[i];
  const message={id,role,kind,text,at},n=Buffer.byteLength(JSON.stringify(message))+1;
  if(bytes+n>52_000){
   if(!messages.length)messages.push({...message,text:Array.from(text).slice(0,6500).join('')+'…'});
   break;
  }
  messages.push(message);bytes+=n;
 }
 return {agent:mobileSeat(x),pending,canSteer:canSteer(x),ownerProgress:ownerProgress(x),
  hasOlder:messages.length<history.length,messages:messages.reverse()};
}
export function upgrade(old){
 if(old.version===2)return addSlots(old);
 if(old.version!==1||!Array.isArray(old.seats))bad(422,'Invalid transcript schema');
 if(old.seats.some(x=>x.pending?.status==='waiting'))bad(409,'Wait for legacy questions before migrating');
 // Preserve original owner transcript, state, run evidence and timestamps; source marker makes it read-only.
 return {...old,version:2,seats:old.seats.map(x=>({...x,source:'legacy-archive'}))};
}
function seat(s,seatId){
 const x=s.seats.find(x=>x.id===validId(seatId,'seatId'));
 if(!x)bad(404,'Seat not found');
 return x;
}
function note(x,role,kind,text,extra={}){
 if(x.messages.length>=maxEntries)bad(507,'Transcript limit reached');
 x.messages.push({id:id(),role,kind,text,at:new Date().toISOString(),...extra});
}
function settle(x,status,answer=null,at=Date.now()){
 if(!x.pending||x.pending.status!=='waiting')return null;
 const q=x.pending;
 q.status=status;
 q.result={ok:true,action:'dot.ask-questions',seatId:x.id,questionId:q.id,
  requestId:q.requestId,status,answer,openedAt:q.openedAt,settledAt:at,waitedMs:at-q.openedAt};
 return q;
}
export function expire(s,at=Date.now()){
 for(const x of s.seats.filter(active)){
  if(['starting','resuming'].includes(x.state)&&x.startBy<=at){abandonResume(x);x.state='stopped';}
  if(expired(x,at)&&!['timed-out','closing','replacing','resuming'].includes(x.state)&&x.pending?.status!=='waiting')x.state='stopped';
 }
}
export function reconnect(s){
 for(const x of s.seats.filter(active)){
  if(x.pending){
   const i=x.questions.findIndex(q=>q.id===x.pending.id);
   if(i<0)throw Error('Stored question is missing from its transcript');
   // JSON loads separate objects for this pointer and its history entry.
   if(x.pending.result&&!x.questions[i].result)x.questions[i]=x.pending;
   x.pending=x.questions[i];
  }
  if(x.pending?.status==='waiting')x.run.durable=true;
  if(x.state==='waiting'||x.state==='working')x.state='disconnected';
 }
 return s;
}
export function disconnect(s,questionId){
 const x=s.seats.find(x=>x.state==='waiting'&&x.pending?.id===questionId&&x.pending.status==='waiting');
 if(x)x.state='disconnected';
}
export function owner(s,command,a,hasWaiter=()=>false,files=[],directive=null){
 const at=Date.now();
 if(command==='create')bad(405,'Only Dot can start worker seats');
 const x=seat(s,a.seatId);
 if(command==='delete-archive'){
  if(Object.keys(a).sort().join(',')!=='confirmed,generation,seatId,slot'||a.confirmed!==true||
     a.slot!==(x.slot??null)||a.generation!==(x.generation??null)||!archivable(x))
   bad(409,'Confirm deletion of the exact archived chat');
  if(x.archiveDeletedAt)return {ok:true,deleted:true,duplicate:true};
  if(x.pending?.status==='waiting')bad(409,'Only a settled archived chat may be deleted');
  // Retain only roster linkage/receipts for generation fencing, never the chat.
  x.messages=[];x.questions=[];x.reports=[];x.steers=[];x.pending=null;
  delete x.title;x.archiveDeletedAt=at;
  return {ok:true,deleted:true,duplicate:false};
 }
 if(x.source!=='dot-worker')bad(409,'Archived transcript is read-only');
 if(command==='mode')return switchMode(s,x,a,at);
 if(x.mode==='api'&&['answer','steer','delete-steer'].includes(command))bad(409,'API seat cannot receive chat messages');
 if(command==='close')return closeIntent(x,a,at,helpers);
 if(command==='delete-steer'){
  if(Object.keys(a).sort().join(',')!=='generation,seatId,slot,steerId'||a.slot!==x.slot||a.generation!==x.generation||x.close||!active(x))
   bad(409,'Deleting a direction requires the current non-closing worker');
  const row=x.steers?.find(v=>v.id===validId(a.steerId,'steerId'));
  if(!row)bad(404,'Pending direction not found');
  if(row.removedAt)return {ok:true,removed:true,duplicate:true};
  if(row.deliveredAt||row.ack||x.pending?.continueSteerIds?.includes(row.id))bad(409,'Direction already committed; send a correction instead');
  row.fingerprint??=digest(row.text);row.removedAt=at;delete row.text;delete row.workerText;delete row.files;
  x.messages=x.messages.filter(m=>m.steerId!==row.id);
  return {ok:true,removed:true,duplicate:false};
 }
 const composed=a.composer===1;
 const scope=composed&&a.slot===x.slot&&a.generation===x.generation&&!x.close&&active(x);
 const filesMeta=files.length?{files}:{};
 const textOrFiles=(value,name)=>{
  if(!composed)return str(value,name,16000);
  if(typeof value!=='string'||Buffer.byteLength(value)>16000||(!value.trim()&&!files.length))bad(422,'Invalid '+name);
  return value;
 };
 const bundleFingerprint=text=>digest([text,files.map(({name,size,sha256})=>({name,size,sha256}))]);
 if(command==='steer'){
  if(composed?!scope:Object.keys(a).sort().join(',')!=='generation,requestId,seatId,slot,text'||a.slot!==x.slot||a.generation!==x.generation||x.close||!active(x))
   bad(409,'Steering requires the current non-closing worker');
  const rid=requestId(a.requestId),text=textOrFiles(a.text,'steering message');
  const old=x.steers?.find(v=>v.requestId===rid);
  if(old){
   if(composed){
    if(old.fingerprint!==bundleFingerprint(text))bad(409,'Direction retry does not match the original');
    return {ok:true,steerId:old.id,duplicate:true,removed:!!old.removedAt};
   }
   if(old.removedAt){if(old.fingerprint!==digest(text))bad(409,'Steering request already used for different content');return {ok:true,steerId:old.id,duplicate:true,removed:true};}
   if(old.text!==text)bad(409,'Steering request already used for different content');
   return {ok:true,steerId:old.id,duplicate:true};
  }
  const queueForQuestion=composed&&Object.hasOwn(a,'forQuestionId')&&x.pending?.polling===true&&
   x.pending.status==='waiting'&&x.pending.id===a.forQuestionId;
  if(composed&&(Object.hasOwn(a,'forQuestionId')?!queueForQuestion:!canSteer(x)))
   bad(409,'Composer changed; review the current question before sending');
  // Leave room for a pending owner answer.
  if(x.pending?.status==='waiting'&&x.messages.length>=maxEntries-1)bad(507,'Transcript limit reached');
  if(Buffer.byteLength(JSON.stringify([...(x.steers??[]).filter(v=>!v.ack&&!v.removedAt).map(v=>v.workerText??v.text),directive??text]))>24000)bad(409,'Pending directions are full; wait for the worker to pick them up');
  const row={id:id(),requestId:rid,text,...(directive?{workerText:directive}:{}),recordedAt:at,...filesMeta,...(composed?{fingerprint:bundleFingerprint(text)}:{})};
  note(x,'user','steer',text,{steerId:row.id,...filesMeta});
  (x.steers??=[]).push(row);
  return {ok:true,steerId:row.id,duplicate:false};
 }
 if(command==='answer'){
  const q=x.questions.find(q=>q.id===validId(a.questionId,'questionId'));
  if(!q)bad(409,'This question is no longer current');
  if(composed&&!scope)bad(409,'Answer requires the current worker generation');
  if(Object.hasOwn(a,'steerIds')){
   if(Object.keys(a).sort().join(',')!=='generation,questionId,seatId,slot,steerIds'||
      a.slot!==x.slot||a.generation!==x.generation||x.close||!active(x)||x.pending?.id!==q.id||!q.polling||
      !Array.isArray(a.steerIds)||a.steerIds.length<1||a.steerIds.length>maxEntries)
    bad(409,'Continue requires the current question and queued directions');
   if(q.status==='answered'&&JSON.stringify(q.continueSteerIds)===JSON.stringify(a.steerIds))
    return {answered:true,duplicate:true,canSteer:canSteer(x)};
   const pending=(x.steers??[]).filter(v=>!v.deliveredAt&&!v.ack&&!v.removedAt).map(v=>v.id);
   if(q.status!=='waiting'||JSON.stringify(a.steerIds)!==JSON.stringify(pending))
    bad(409,'Directions or question changed; refresh before continuing');
   const answer='Continue with my queued directions. If they do not answer your question, ask again. This is not consent or approval for any action.';
   note(x,'user','answer',answer,{questionId:q.id});
   q.continueSteerIds=[...a.steerIds];
   return {answered:!!settle(x,'answered',answer,at),canSteer:canSteer(x)};
  }
  const answer=textOrFiles(a.answer,'answer');
  if(q.status==='answered'&&(q.typedAnswer??q.result.answer)===answer&&(composed?q.answerFingerprint===bundleFingerprint(answer):!q.result.files?.length))return {answered:true,duplicate:true,canSteer:canSteer(x)};
  if(q.id!==x.pending?.id||q.status!=='waiting'||x.state==='closed')bad(409,'This question is closed or no longer current');
  note(x,'user','answer',answer,{questionId:q.id,...filesMeta});
  if(directive)q.typedAnswer=answer;
  const result=settle(x,'answered',directive??answer,at);
  if(composed){q.answerFingerprint=bundleFingerprint(answer);Object.assign(q.result,filesMeta);}
  if(hasWaiter(q.id)&&x.state==='waiting'){x.state='working';q.deliveredAt=at;}
  return {answered:!!result,canSteer:canSteer(x)};
 }
 bad(404,'Unknown owner action');
}
function retiredRegistrationFingerprint(input,list,replacement){
 if(!replacement)return {list,replacement:null}; // legacy initial registration idempotency
 return {list,replacement,closeId:input.closeId,slot:input.slot,generation:input.generation};
}
export function register(s,input,at=Date.now()){
 const list=input.workers, replacement=input.replaceSeatId;
 if(!Array.isArray(list))bad(422,'Expected a Dot worker list');
 const request=requestId(input.requestId);
 const digestValue=digest(retiredRegistrationFingerprint(input,list,replacement));
 const prior=s.registrations?.find(x=>x.requestId===request);
 if(prior){
  if(prior.fingerprint!==digestValue)bad(409,'Registration ID already used for a different roster');
  return {workers:prior.workers,duplicate:true};
 }
 const retired=replacement?seat(s,replacement):null;
 if(retired){
  if(retired.source!=='dot-worker'||retired.state!=='replacing'||!retired.close?.terminal||retired.candidateSeat||
     retired.close.id!==input.closeId||retired.slot!==input.slot||retired.generation!==input.generation)
   bad(409,'Replacement requires terminal confirmation for the exact retained slot and close ID');
  if(list.length!==1||list[0]?.label!==retired.label)bad(422,'Replace one worker and retain the slot label');
 }else if(list.length!==cap||s.seats.some(x=>x.source==='dot-worker')){
  bad(409,'The initial roster requires exactly five new native workers');
 }
 if(s.seats.filter(x=>!x.archiveDeletedAt).length+list.length>100)bad(507,'Archived seat limit reached');
 const names=new Set(),identities=new Set();
 const workers=list.map((row,i)=>{
  if(!row||Object.keys(row).sort().join(',')!=='label,worker')bad(422,'Invalid Dot worker entry');
  const label=str(row.label,'label',80),worker=str(row.worker,'worker',240);
  if(!/^\/root\/[a-zA-Z0-9_]+$/.test(worker))bad(422,'Native worker identity required');
  if(names.has(label)||identities.has(worker)||s.seats.some(x=>x.run?.worker===worker))bad(409,'Worker identities and roster names must be unique');
  names.add(label);identities.add(worker);
  const x={id:id(),label,source:'dot-worker',state:retired?'candidate':'starting',slot:retired?.slot??i+1,generation:retired?retired.generation+1:1,startBy:at+120000,messages:[],reports:[],questions:[],pending:null,
   run:{id:id(),worker,expiresAt:at+runMs},replacementOf:replacement??null};
  s.seats.push(x);
  return {seatId:x.id,runId:x.run.id,worker,expiresAt:x.run.expiresAt,label,slot:x.slot,generation:x.generation,...(retired?{replaceSeatId:retired.id,replacesGeneration:retired.generation,closeId:retired.close.id}:{})};
 });
 if(retired)retired.candidateSeat=workers[0].seatId;
 (s.registrations??=[]).push({requestId:request,fingerprint:digestValue,workers});
 return {workers,duplicate:false};
}
export function stop(s,a,at=Date.now()){
 const x=seat(s,a.seatId);
 if(x.source!=='dot-worker'||!x.run||x.run.id!==validId(a.runId,'runId')||x.run.worker!==a.worker)bad(403,'Worker identity and lease must match');
 if(x.state==='candidate'){
  const parent=seat(s,x.replacementOf);
  if(parent.candidateSeat===x.id)delete parent.candidateSeat;
  x.state='failed-candidate';return {state:x.state};
 }
 if(x.state==='closing'){x.close.workerStoppedAt??=at;return {state:x.state};}
 if(['closed','replacing','failed-candidate'].includes(x.state))return {state:x.state};
 abandonResume(x);
 x.state='stopped';
 return {state:x.state};
}
export function intents(s){
 return s.seats.filter(x=>['closing','replacing'].includes(x.state)&&x.close)
  .map(x=>({state:x.state,close:closeFields(x),worker:x.run.worker,acknowledged:!!x.close.ack,
   receiptId:x.close.ack?.receiptId??null,candidate:!!x.candidateSeat}));
}
export function recover(s,a,at=Date.now()){
 const x=seat(s,a.seatId);
 requestId(a.requestId);
 if(x.source!=='dot-worker')bad(409,'Not a native worker');
 return claimResume(x,a,at,helpers);
}
export function terminal(s,a,at=Date.now()){
 const x=seat(s,a.seatId);
 requestId(a.requestId);
 if(x.source!=='dot-worker'||!x.close||x.run?.id!==validId(a.runId,'runId'))bad(403,'Current retiring worker scope required');
 return confirmTerminal(x,a,at,helpers);
}
export function tool(s,name,a,at=Date.now()){
 const x=seat(s,a.seatId),rid=requestId(a.requestId);
 if(x.source!=='dot-worker'||!x.run||x.run.id!==validId(a.runId,'runId'))bad(403,'Active seat lease required');
 if(name==='dot.report'&&a.closeAck)return acknowledge(x,a,at,helpers);
 if(name==='dot.report'&&a.ready)return activate(x,s.seats.find(y=>y.id===x.replacementOf),a,at,helpers);
 if(x.state==='closing'&&!x.close.ack&&['dot.report','dot.ask-questions'].includes(name))return closingReply(x,name);
 if(name==='dot.report'&&a.resumeAck)return ackResume(x,a,at,helpers);
 if(['closed','replacing','candidate','failed-candidate','resuming'].includes(x.state)||x.close?.ack)bad(409,'This worker generation cannot publish or receive answers');
 if(name==='dot.ask-questions'&&a.action==='api-poll')return workerPoll(s,x,a,at);
 if(name==='dot.report'&&Object.hasOwn(a,'api'))return reportAPI(s,x,a,at);
 if(x.mode==='api')return modeControl();
 if(name==='dot.report'){
  const fields=Object.keys(a).sort().join(',');
  if(!['requestId,runId,seatId,text','requestId,runId,seatId,title','requestId,runId,seatId,text,title'].includes(fields))bad(422,'Invalid report fields');
  const text=Object.hasOwn(a,'text')?str(a.text,'text',24000):null,title=Object.hasOwn(a,'title')?reportTitle(a.title):null;
  const fp=title===null?digest(text):digest({text,title});
  const old=x.reports.find(r=>r.requestId===rid);
  if(old){if(old.digest!==fp)bad(409,'Report ID already used for different content');return {...old.receipt,duplicate:true};}
  if(['closed','stopped','disconnected','timed-out'].includes(x.state)||expired(x,at))bad(409,'Seat is not connected or its startup lease expired');
  if(x.reports.length>=2000)bad(507,'Report log limit reached');
  if(text!==null){
   if(x.pending?.status==='waiting'&&x.messages.length>=maxEntries-1)bad(507,'Transcript limit reached');
   note(x,'assistant','report',text);
  }
  if(title!==null)x.title=title;
  if(x.state==='starting')x.state='working';
  const receipt={ok:true,action:name,seatId:x.id,requestId:rid,receiptId:id(),recordedAt:at,...(title===null?{}:{title})};
  x.reports.push({requestId:rid,digest:fp,receipt});
  return {...receipt,duplicate:false};
 }
 if(name==='dot.ask-questions'){
  if(['steer-poll','steer-ack'].includes(a.action)){
   const keys=Object.keys(a).sort().join(',');
   if(keys!==(a.action==='steer-poll'?'action,requestId,runId,seatId':'action,requestId,runId,seatId,steerId'))
    bad(422,'Invalid steering control fields');
   if(!['working','waiting','disconnected'].includes(x.state)||expired(x,at))bad(409,'Worker is not active');
   const busyQuestion=x.pending?.status==='waiting'||(x.pending?.polling&&x.pending.status==='answered'&&!x.pending.pollAck);
   if(busyQuestion){if(a.action==='steer-ack')bad(409,'Acknowledge these directions with the answer');return {ok:true,status:'deferred'};}
   const next=x.steers?.find(v=>!v.ack&&!v.removedAt);
   if(a.action==='steer-poll'){if(next)next.deliveredAt??=at;return {ok:true,status:next?'steer':'empty',
    ...(next?{steer:{id:next.id,text:next.workerText??next.text,...(next.files?.length?{files:next.files}:{})}}:{})};}
   const row=x.steers?.find(v=>v.id===validId(a.steerId,'steerId'));
   if(!row||row.removedAt||!row.deliveredAt||(next!==row&&!row.ack))bad(409,'Only the next steering message can be acknowledged');
   if(row.ack&&(row.ack.requestId!==rid||row.ack.runId!==x.run.id))bad(409,'Steering already acknowledged');
   const duplicate=!!row.ack;
   row.ack??={requestId:rid,runId:x.run.id,receiptId:id(),at};
   return {ok:true,status:'steer-acknowledged',steerId:row.id,receiptId:row.ack.receiptId,duplicate};
  }
  if(['poll','ack'].includes(a.action)){
   const keys=Object.keys(a).sort().join(',');
   if(keys!=='action,questionId,requestId,runId,seatId'&&(a.action!=='ack'||keys!=='action,questionId,requestId,runId,seatId,steerIds'))bad(422,'Invalid question poll fields');
   const q=x.pending;
   if(!q?.polling||q.id!==validId(a.questionId,'questionId'))bad(409,'Question is not current for this worker');
   if(!['waiting','working','disconnected'].includes(x.state)||expired(x,at))bad(409,'Worker is not active');
   const reply={ok:true,action:name,seatId:x.id,slot:x.slot,generation:x.generation,questionId:q.id};
   if(q.status==='waiting'){
    if(a.action==='ack')bad(409,'No answer to acknowledge');
    x.state='waiting';
    return {...reply,status:'pending',pollAfterMs:3000};
   }
   if(q.status!=='answered')bad(409,'Question is not answerable');
   if(a.action==='poll'){
    q.steerBatch??=(x.steers??[]).filter(v=>!v.ack&&!v.removedAt&&(!q.continueSteerIds||q.continueSteerIds.includes(v.id))).map(v=>{v.deliveredAt??=at;return {id:v.id,text:v.workerText??v.text,...(v.files?.length?{files:v.files}:{})};});
    return {...reply,status:'answered',steers:q.steerBatch,answer:q.result.answer,...(q.result.files?.length?{files:q.result.files}:{}),acknowledged:!!q.pollAck};
   }
   if(!q.steerBatch)bad(409,'Read the answer batch before acknowledging');
   const steerIds=a.steerIds??[];
   if(!Array.isArray(steerIds)||JSON.stringify(steerIds)!==JSON.stringify(q.steerBatch.map(v=>v.id)))
    bad(409,'Ack must identify the exact ordered directions received');

   if(q.pollAck&&q.pollAck.requestId!==rid)bad(409,'Use the original answer acknowledgement ID');
   const duplicate=!!q.pollAck;
   q.pollAck??={requestId:rid,receiptId:id()};
   for(const selected of q.steerBatch){
    const row=x.steers.find(v=>v.id===selected.id);
    if(!row)bad(409,'Steering record missing');
    row.ack??={requestId:rid,runId:x.run.id,receiptId:q.pollAck.receiptId,at};
   }
   q.deliveredAt??=at;x.state='working';
   return {...reply,status:'acknowledged',receiptId:q.pollAck.receiptId,duplicate};
  }
  const opening=a.action==='open';
  const openReply=q=>({ok:true,action:name,seatId:x.id,slot:x.slot,generation:x.generation,questionId:q.id,
   status:q.status==='waiting'?'pending':q.status,...(q.status==='waiting'?{pollAfterMs:3000}:{})});
  const fields=Object.keys(a).sort().join(',');
  if(!['question,requestId,runId,seatId','question,requestId,runId,seatId,waitMs','action,question,requestId,runId,seatId'].includes(fields))bad(422,'Invalid question fields');
  // A legacy client may still specify a transport window. It never expires the question.
  if(a.action!==undefined&&!opening)bad(422,'Unknown question action');
  if(a.waitMs!==undefined&&(!Number.isInteger(a.waitMs)||a.waitMs<1000||a.waitMs>120000))bad(422,'Invalid legacy waitMs');
  const question=str(a.question,'question',2400);
  const old=x.questions.find(q=>q.requestId===rid);
  if(old){
   if(old.question!==question)bad(409,'Question ID already used for different content');
   if(opening){
    if(x.pending?.id!==old.id)bad(409,'Question is no longer current');
    if(!['waiting','working'].includes(x.state))bad(409,'Worker is not active');
    old.polling=true;
    return openReply(old);
   }
   if(old.polling)bad(409,'Use nonblocking poll for this question');

   if(old.result){
    if(old.status==='answered'&&x.state==='working')old.deliveredAt??=at;
    return {...old.result,replayed:true};
   }
   if(x.state==='stopped')bad(409,'The worker stopped; the question remains answerable by the owner');
   x.state='waiting';
   return {pending:true,seatId:x.id,questionId:old.id};
  }
  if(['timed-out','stopped','disconnected'].includes(x.state)||expired(x,at))bad(409,'Seat live turn is unavailable; wait for Dot or close the seat');
  if(x.pending?.status==='waiting')bad(409,'Seat already has an unanswered question');
  if(x.pending?.polling&&x.pending.status==='answered'&&!x.pending.pollAck)bad(409,'Acknowledge the previous answer first');
  if(x.messages.length>=maxEntries-1)bad(507,'Transcript limit reached');
  const q={id:id(),requestId:rid,question,openedAt:at,status:'waiting',result:null,...(opening?{polling:true}:{})};
  note(x,'assistant','question',question,{questionId:q.id});
  x.run.durable=true;
  x.questions.push(q);x.pending=q;x.state='waiting';
  return opening?openReply(q):{pending:true,seatId:x.id,questionId:q.id};
 }
 bad(404,'Unknown tool');
}
