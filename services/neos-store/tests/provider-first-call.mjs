import assert from 'node:assert/strict';
import {spawn,execFileSync} from 'node:child_process';
import {once} from 'node:events';
import fs from 'node:fs/promises';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import {createHash} from 'node:crypto';

const [native,store,cli]=process.argv.slice(2);
assert.ok([native,store,cli].every(v=>v&&path.isAbsolute(v)));
const dir=await fs.realpath(await fs.mkdtemp(path.join(os.tmpdir(),'neos-roster-test-')));
const root=path.join(dir,'store'), legacy=path.join(dir,'legacy.json');
await fs.mkdir(root,{mode:0o700});
await fs.mkdir(path.join(root,'uploads'),{mode:0o700});
const owner='a'.repeat(48), bridge='b'.repeat(48);
const old={version:2,seats:[{id:'1'.repeat(48),source:'dot-worker',slot:1,generation:1,label:'Legacy seat',state:'working',mode:'chat',messages:[],questions:[],directions:[],reports:[],pending:null,run:{id:'2'.repeat(48),worker:'/root/legacy',durable:true}}]};
for(const [f,value] of [[legacy,JSON.stringify(old)],[path.join(root,'owner.key'),owner],[path.join(root,'bridge.key'),bridge]])await fs.writeFile(f,value,{mode:0o600});
execFileSync(store,['import',legacy,path.join(root,'neos.db')]);
const probe=net.createServer().listen(0,'127.0.0.1');await once(probe,'listening');
const port=probe.address().port;await new Promise(resolve=>probe.close(resolve));
const origin='http://127.0.0.1:'+port;
let child,session;
async function call(route,body,headers={}){
 const response=await fetch(origin+route,{method:body===undefined?'GET':'POST',
  headers:{...(body===undefined?{}:{'Content-Type':'application/json'}),...headers},
  body:body===undefined?undefined:JSON.stringify(body)});
 return [response.status,await response.json()];
}
async function start(){
 child=spawn(native,[root,String(port)],{stdio:['ignore','ignore','inherit']});
 for(let i=0;i<100;i++){
  try{if((await call('/health'))[0]===200)break}catch{}
  assert.equal(child.exitCode,null);
  await new Promise(r=>setTimeout(r,30));
 }
 const [code,value]=await call('/owner/login',{key:owner},{Origin:origin});
 assert.equal(code,200);session=value.session;
}
async function stop(){
 if(child?.exitCode===null){const done=once(child,'exit');child.kill('SIGTERM');await done;}
 child=null;
}
const asOwner=(route,body)=>call('/owner/'+route,body,{Authorization:'Seat '+session,Origin:origin});
const tool=(name,args)=>call('/private/tool',{name,arguments:args},{Authorization:'Dot '+bridge});
async function runCli(...args){
 const proc=spawn(cli,['neos',...args,'--state',root,'--port',String(port)],{stdio:['ignore','pipe','pipe']});
 let out='',err='';
 proc.stdout.on('data',b=>out+=b);proc.stderr.on('data',b=>err+=b);
 const [code]=await once(proc,'close');
 assert.equal(code,0,err);return JSON.parse(out);
}
const digest=s=>createHash('sha256').update(s).digest('hex');
const first=(seatId,question,requestId='first')=>({seatId,action:'open',requestId,question});
try{
 await start();
 // Seats saved before hosts were named stay unlisted until one host adopts them.
 const unnamed=await runCli('list','--json');
 assert.equal(unnamed.unownedLegacySeats,true);assert.equal(unnamed.seats.length,0);
 assert.deepEqual(await runCli('host','--provider','dot','--adopt-legacy'),{ok:true,provider:'dot',modelApi:true,legacy:true});
 assert.equal((await asOwner('roster',{action:'host',provider:'other',adoptLegacy:true}))[0],409);
 const rosterBefore=await runCli('list','--json');
 assert.equal(rosterBefore.seats[0].seatId,'dot.1');
 assert.equal(rosterBefore.seats[0].workerId,'/root/legacy');
 assert.deepEqual(rosterBefore.targets,{dot:5});
 assert.equal(rosterBefore.unownedLegacySeats,false);
 const q=first('muse.1','Synthetic question');
 assert.deepEqual(await tool('dot.ask-questions',q),[200,{ok:false,status:'registration_pending',retryAfterMs:3000}]);
 assert.equal((await asOwner('state'))[1].seats.length,1);
 assert.equal((await call('/owner/roster',{action:'list'},{Authorization:'Dot '+bridge,Origin:origin}))[0],401);
 const privateFile=path.join(dir,'muse.proof');
 const bind=await runCli('bind','--seat','muse.1','--worker','muse:fixture-1','--proof-file',privateFile);
 assert.equal(bind.state,'registration_pending');
 const proof=await fs.readFile(privateFile,'utf8');
 assert.equal((await fs.stat(privateFile)).mode&0o777,0o600);
 assert.ok(!JSON.stringify(bind).includes(proof));
 assert.equal((await runCli('bind','--seat','muse.1','--worker','muse:fixture-1','--proof-file',privateFile)).duplicate,true);
 assert.equal((await asOwner('state'))[1].seats.length,1);
 assert.equal((await asOwner('roster',{action:'bind',seatId:'muse.1',workerId:'muse:wrong',proofDigest:digest('c'.repeat(48))}))[0],409);
 assert.equal((await tool('dot.ask-questions',q))[0],403);
 assert.equal((await tool('dot.ask-questions',{...q,bindingProof:'c'.repeat(48)}))[0],403);
 assert.equal((await tool('dot.ask-questions',{...q,bindingProof:proof,question:''}))[0],422);
 assert.equal((await asOwner('state'))[1].seats.length,1);
 const [one,two]=await Promise.all([tool('dot.ask-questions',{...q,bindingProof:proof}),tool('dot.ask-questions',{...q,bindingProof:proof})]);
 assert.equal(one[0],200);assert.deepEqual(one,two);
 const {seatId,runId,questionId,generation,slot}=one[1];
 assert.match(runId,/^[a-f0-9]{48}$/);assert.equal(slot,1001);
 assert.equal((await asOwner('state'))[1].seats.length,2);
 assert.equal((await tool('dot.ask-questions',{...q,bindingProof:proof,question:'Different text'}))[0],409);
 assert.equal((await asOwner('mode',{seatId,slot,generation,mode:'api'}))[0],409);
 assert.equal((await asOwner('answer',{seatId,slot,generation,questionId,answer:'Fictional reply'}))[0],200);
 const scope={seatId,runId,questionId};
 const delivered=await tool('dot.ask-questions',{...scope,requestId:'poll',action:'poll'});
 assert.equal(delivered[1].answer,'Fictional reply');
 assert.equal((await tool('dot.ask-questions',{...scope,requestId:'ack',action:'ack'}))[1].status,'acknowledged');
 assert.equal((await tool('dot.report',{seatId,runId,requestId:'result',text:'Fictional result'}))[0],200);
 assert.equal((await tool('dot.ask-questions',{seatId,runId,requestId:'next',action:'open',question:'Next sample?'}))[0],200);
 assert.equal((await runCli('list','--provider','muse')).seats[0].contactFresh,true);

 await runCli('target','--provider','dot','--count','8');
 const dotFile=path.join(dir,'dot.proof');
 await runCli('bind','--seat','dot.8','--worker','/root/new_dot_fixture','--proof-file',dotFile);
 const dotProof=await fs.readFile(dotFile,'utf8');
 const report={seatId:'dot.8',requestId:'first-report',text:'Distinct Dot fixture'};
 assert.equal((await tool('dot.report',{...report,bindingProof:proof}))[0],403);
 const dot=await tool('dot.report',{...report,bindingProof:dotProof});assert.equal(dot[0],200);
 assert.deepEqual(dot,await tool('dot.report',{...report,bindingProof:dotProof}));
 await runCli('target','--provider','dot','--count','1');
 assert.equal((await runCli('list','--provider','dot')).seats.length,2);
 // Any new host name works with no code for it; its seats get their own band.
 await runCli('target','--provider','duet','--count','2');
 const duetFile=path.join(dir,'duet.proof');
 await runCli('bind','--seat','duet.1','--worker','session_fixture01','--proof-file',duetFile);
 const duetOpen=await tool('dot.ask-questions',{...first('duet.1','Generic host?'),bindingProof:await fs.readFile(duetFile,'utf8')});
 assert.equal(duetOpen[0],200);assert.equal(duetOpen[1].slot,2001);
 assert.equal((await asOwner('mode',{seatId:duetOpen[1].seatId,slot:2001,generation:1,mode:'api'}))[0],409);
 assert.equal((await asOwner('roster',{action:'bind',seatId:'duet.3',workerId:'session_fixture02',proofDigest:digest('d'.repeat(48))}))[0],409);
 assert.equal((await tool('dot.ask-questions',first('unknown-host.1','Before any binding?')))[1].status,'registration_pending');
 const all=await runCli('list');
 assert.deepEqual(all.targets,{dot:1,muse:5,duet:2});assert.deepEqual(all.modelApi,{dot:true,muse:false,duet:false});
 assert.equal((await runCli('list','--provider','duet')).seats.length,1);
 // Each host with model API on gets its own pool, addressed as neo/<host>s.
 const duetSeat={seatId:duetOpen[1].seatId,slot:2001,generation:1};
 const duetRun={seatId:duetOpen[1].seatId,runId:duetOpen[1].runId};
 const model=(m,input='Pool marker')=>asOwner('model',{action:'create',body:{model:m,input}});
 assert.equal((await model('neo/duets'))[0],422);
 assert.deepEqual(await runCli('host','--provider','duet','--model-api','on'),{ok:true,provider:'duet',modelApi:true,legacy:false});
 assert.equal((await asOwner('mode',{...duetSeat,mode:'api'}))[0],200);
 assert.equal((await model('neo/duets'))[0],503);
 assert.equal((await tool('dot.ask-questions',{...duetRun,requestId:'duet-online',action:'api-poll'}))[1].status,'api-idle');
 const queued=await model('neo/duets');
 assert.equal(queued[0],202);assert.equal(queued[1].model,'neo/duets');
 assert.equal((await model('neo/muses'))[0],422);
 assert.equal((await model('neo/dots'))[0],503);
 assert.equal((await model('neo/unknowns'))[0],422);
 const claim=(await tool('dot.ask-questions',{...duetRun,requestId:'duet-claim',action:'api-poll'}))[1];
 assert.equal(claim.job.responseId,queued[1].id);
 assert.equal((await tool('dot.report',{...duetRun,requestId:'duet-report',api:{responseId:claim.job.responseId,
  leaseId:claim.job.leaseId,kind:'completed',text:'Duet pool marker'}}))[0],200);
 const done=(await asOwner('model',{action:'get',id:queued[1].id}))[1];
 assert.equal(done.status,'completed');assert.equal(done.model,'neo/duets');
 assert.equal(done.output[0].content[0].text,'Duet pool marker');
 assert.equal((await asOwner('model',{action:'create',body:{model:'neo/dots',input:'Cross-pool continuation',
  previous_response_id:queued[1].id}}))[0],409);
 assert.equal((await asOwner('mode',{...duetSeat,mode:'chat'}))[0],200);
 await stop();await start();
 assert.deepEqual(one,await tool('dot.ask-questions',{...q,bindingProof:proof}));
 const grantPath=path.join(dir,'muse.resume');
 const result=await runCli('recover','--seat','muse.1','--worker','muse:fixture-1','--generation','1',
  '--status','cancelled','--observed-at',String(Date.now()),'--request-id','recovery','--grant-file',grantPath);
 assert.equal(result.privateGrantFile,grantPath);
 const grant=JSON.parse(await fs.readFile(grantPath,'utf8'));
 assert.equal(grant.seatId,seatId);assert.notEqual(grant.runId,runId);
 assert.equal(grant.recover.requestId,'next');
 assert.equal((await tool('dot.ask-questions',{...q,bindingProof:proof}))[0],409);
 assert.equal((await tool('dot.report',{seatId,runId,requestId:'stale',text:'old assignment'}))[0],403);
 assert.equal((await tool('dot.report',{seatId,runId:grant.runId,requestId:'resume-ack',resumeAck:{
  resumeId:grant.resumeId,worker:grant.worker,generation:grant.generation,slot:grant.slot}}))[1].status,'resumed');
 const pending=await tool('dot.ask-questions',{seatId,runId:grant.runId,...{action:'open',requestId:'next',question:'Next sample?'}});
 assert.equal(pending[1].status,'pending');
 assert.equal((await asOwner('close',{seatId,slot,generation,confirmed:true}))[0],200);
 const closing=await tool('dot.ask-questions',{seatId,runId:grant.runId,requestId:'closing-poll',action:'poll',questionId:pending[1].questionId});
 assert.equal(closing[1].status,'closing');
 assert.equal((await tool('dot.report',{seatId,runId:grant.runId,requestId:'close-ack',
  closeAck:{slot,generation,closeId:closing[1].close.closeId,quiescent:true}}))[1].status,'close-ack');
 await runCli('confirm-close','--seat','muse.1','--worker','muse:fixture-1','--generation','1','--status','completed',
  '--observed-at',String(Date.now()),'--request-id','closure');
 const newProofFile=path.join(dir,'muse-replacement');
 await runCli('bind','--seat','muse.1','--worker','muse:fixture-2','--replace-generation','1','--proof-file',newProofFile);
 assert.equal((await tool('dot.ask-questions',{...q,bindingProof:proof}))[0],403);
 const newProof=await fs.readFile(newProofFile,'utf8');
 const next=await tool('dot.ask-questions',{...first('muse.1','Fictional replacement?'),bindingProof:newProof});
 assert.equal(next[0],200);assert.equal(next[1].generation,2);
 const state=(await asOwner('state'))[1];
 assert.ok(state.archive.some(s=>s.id===seatId));
 assert.ok(state.seats.some(s=>s.id===next[1].seatId));
 const nextScope={seatId:next[1].seatId,runId:next[1].runId,questionId:next[1].questionId};
 const fixtureText='Mentioned earlier: the fixture color is indigo.';
 assert.equal((await tool('dot.report',{seatId:nextScope.seatId,runId:nextScope.runId,
  requestId:'before-renew-report',text:fixtureText}))[0],200);
 const renewalFile=path.join(dir,'renew.grant'), checkpoint=path.join(dir,'renew.checkpoint');
 await fs.writeFile(checkpoint,'Waiting safely; no operation in flight.',{mode:0o600});
 const renewalArgs=['renew','--seat','muse.1','--worker','muse:fixture-3','--previous-worker','muse:fixture-2',
  '--generation','2','--status','cancelled','--observed-at',String(Date.now()),'--request-id','renew-fixture',
  '--checkpoint-file',checkpoint];
 const renewed=await runCli(...renewalArgs,'--grant-file',renewalFile);
 const handoff=JSON.parse(await fs.readFile(renewalFile,'utf8'));
 assert.equal((await fs.stat(renewalFile)).mode&0o777,0o600);
 assert.ok(!JSON.stringify(renewed).includes(handoff.runId));
 assert.equal(handoff.seatId,nextScope.seatId);
 assert.equal(handoff.pending.questionId,nextScope.questionId);
 assert.equal(handoff.generation,3);
 assert.ok(handoff.history.messages.some(m=>m.text===fixtureText));
 assert.equal((await tool('dot.ask-questions',{...nextScope,requestId:'fenced',action:'poll'}))[0],403);
 assert.equal((await tool('dot.report',{seatId:handoff.seatId,runId:handoff.runId,requestId:'premature',text:'do not show'}))[0],409);
 const newSeat={seatId:handoff.seatId,slot:handoff.slot,generation:handoff.generation};
 assert.equal((await asOwner('steer',{...newSeat,requestId:'queued-during-renew',text:'Keep the example short'}))[0],200);
 assert.equal((await asOwner('answer',{...newSeat,questionId:nextScope.questionId,answer:'Use my earlier color.'}))[0],200);
 assert.equal((await runCli(...renewalArgs,'--grant-file',path.join(dir,'retry.grant'))).duplicate,true);
 await stop();await start();
 const renewedScope={...nextScope,runId:handoff.runId};
 const resumeArgs={seatId:handoff.seatId,runId:handoff.runId,requestId:'renew-ack',
  resumeAck:{resumeId:handoff.resumeId,generation:handoff.generation,slot:handoff.slot,worker:handoff.worker}};
 assert.equal((await tool('dot.report',resumeArgs))[1].status,'resumed');
 assert.equal((await tool('dot.report',resumeArgs))[1].duplicate,true);
 const page=await tool('dot.ask-questions',{seatId:handoff.seatId,runId:handoff.runId,requestId:'history',action:'history',before:10});
 assert.equal(page[0],200);assert.ok(page[1].messages.some(m=>m.text===fixtureText));
 const renewedPoll=await tool('dot.ask-questions',{...renewedScope,requestId:'renew-poll',action:'poll'});
 assert.equal(renewedPoll[1].answer,'Use my earlier color.');
 assert.equal(renewedPoll[1].steers[0].text,'Keep the example short');
 assert.equal((await tool('dot.ask-questions',{...renewedScope,requestId:'renew-input-ack',action:'ack',steerIds:renewedPoll[1].steers.map(x=>x.id)}))[1].status,'acknowledged');
 const afterRenew=(await asOwner('state'))[1];
 assert.equal(afterRenew.archive.length,state.archive.length);
 assert.equal(afterRenew.seats.find(s=>s.id===handoff.seatId).generation,3);
 assert.ok(!JSON.stringify(afterRenew).includes(handoff.runId));
 console.log('PASS: exact owner CLI, host-neutral registry with legacy adoption, both orders, racing first call, retry, proof isolation, provider targets, worker loop, legacy restart, same-worker recovery, fenced replacement and same-chat renewal with preserved input.');
}finally{await stop();await fs.rm(dir,{recursive:true,force:true});}
