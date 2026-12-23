import {legacyModule} from './legacy-release.mjs';
import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {createInterface} from 'node:readline';
import {once} from 'node:events';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
const [importer,http]=process.argv.slice(2);
assert.ok(importer&&http,'pass neos-store and neos-http binaries');
const {fresh,register,owner}=await legacyModule('state.mjs');
const root=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'neos-http-fixture.')));
let child;
try{
 const state=fresh(), now=Date.now();
 const {workers}=register(state,{requestId:'register',workers:Array.from({length:5},(_,i)=>({
  label:'Synthetic '+i,worker:'/root/synthetic_'+i
 }))},now);
 const [a,other]=workers, api=workers[4];
 owner(state,'mode',{seatId:api.seatId,slot:api.slot,generation:api.generation,mode:'api'});
 const source=path.join(root,'fixture.json'),db=path.join(root,'synthetic-parity.db');
 fs.writeFileSync(source,JSON.stringify(state),{mode:0o600});
 const p=spawnSync(importer,['import',source,db],{encoding:'utf8'});
 assert.equal(p.status,0,p.stderr);
 child=spawn(http,[db],{stdio:['ignore','pipe','inherit']});
 const lines=createInterface({input:child.stdout});
 const [line]=await Promise.race([once(lines,'line'),once(child,'exit').then(()=>{throw Error('fixture exited early');})]);
 lines.close();
 const {origin,owner:key,bridge}=JSON.parse(line);
 const auth=session=>({Origin:origin,Authorization:'Seat '+session});
 const bind=a=>({seatId:a.seatId,runId:a.runId});
 const tuple=a=>({seatId:a.seatId,slot:a.slot,generation:a.generation});
 const tool=(name,args)=>({name,arguments:args});
 const call=async (route,expected,{data,headers={}}={})=>{
  const r=await fetch(origin+route,{method:data===undefined?'GET':'POST',
   signal:AbortSignal.timeout(2500),
   headers:{...(data===undefined?{}:{'Content-Type':'application/json'}),...headers},
   body:data===undefined?undefined:JSON.stringify(data)});
  const json=await r.json();
  assert.equal(r.status,expected,route);
  return json;
 };
 const worker=(name,args,expected=200)=>call('/private/tool',expected,{data:tool(name,args),
  headers:{Authorization:'Dot '+bridge}});
 await call('/health',200);
 await call('/owner/mobile-agents',401);
 await call('/owner/login',403,{data:{key}});
 const {session}=await call('/owner/login',200,{data:{key},headers:{Origin:origin}});
 const access=auth(session), ownerCall=(p,data,code=200)=>call(p,code,{headers:access,data});
 const agents=await call('/owner/mobile-agents',200,{headers:access});
 assert.equal(agents.agents.length,5);
 assert.ok(agents.agents.every(s=>!('runId'in s)&&!('run'in s)));
 assert.equal(agents.agents.find(s=>s.id===api.seatId)?.mode,'api');
 const apiView=await call('/owner/mobile-thread',200,{headers:access,data:tuple(api)});
 assert.equal(apiView.canSteer,false);
 assert.equal(apiView.pending,null);
 const ask={...bind(a),requestId:'question',action:'open',question:'Fictional question?'};
 await call('/private/tool',401,{data:tool('dot.ask-questions',ask),headers:access});
 await call('/private/tool',401,{data:tool('dot.ask-questions',ask),
  headers:{Authorization:'Dot '+bridge,Origin:origin}});
 const {questionId}=await worker('dot.ask-questions',ask);
 const before=await ownerCall('/owner/mobile-thread',tuple(a));
 assert.equal(before.pending.id,questionId);
 const direction=await ownerCall('/owner/steer',{...tuple(a),requestId:'direction',text:'fixture direction'});
 assert.equal((await ownerCall('/owner/mobile-thread',tuple(a))).messages.length,1);
 await ownerCall('/owner/answer',{seatId:a.seatId,questionId,answer:'synthetic answer'});
 const poll=await worker('dot.ask-questions',{...bind(a),requestId:'poll',action:'poll',questionId});
 assert.equal(poll.steers[0].id,direction.steerId);
 await worker('dot.ask-questions',{...bind(a),requestId:'ack',action:'ack',questionId,steerIds:[direction.steerId]});
 await worker('dot.report',{...bind(a),requestId:'report',title:'Fixture finished',text:'Synthetic report'});
 const after=await ownerCall('/owner/mobile-thread',tuple(a));
 assert.equal(after.agent.title,'Fixture finished');
 assert.deepEqual(after.messages.map(m=>m.text),['Fictional question?','fixture direction','synthetic answer','Synthetic report']);
 assert.equal((await ownerCall('/owner/mobile-thread',tuple(other))).messages.length,0);
 await ownerCall('/owner/mobile-thread',{...tuple(a),generation:a.generation+1},409);
 await ownerCall('/owner/mobile-thread',tuple(api),409);
 const pending=await worker('dot.ask-questions',{...bind(a),requestId:'attachment-question',action:'open',question:'Fictional upload?'});
 const compose={...tuple(a),composer:1,questionId:pending.questionId,answer:'',attachments:[{name:'fictional.txt',data:'c3ludGhldGlj'}]};
 assert.equal((await ownerCall('/owner/answer',compose)).answered,true);
 assert.equal((await ownerCall('/owner/answer',compose)).duplicate,true);
 assert.equal(fs.readdirSync(path.join(root,'uploads')).length,1);
 const filePoll=await worker('dot.ask-questions',{...bind(a),requestId:'file-poll',action:'poll',questionId:pending.questionId});
 assert.equal(filePoll.files[0].name,'fictional.txt');
 assert.equal(fs.readFileSync(filePoll.files[0].localPath,'utf8'),'synthetic');
 assert.equal(fs.statSync(filePoll.files[0].localPath).mode & 0o077,0);
 const web=await call('/owner/state',200,{headers:access});
 const visible=web.seats.find(x=>x.id===a.seatId).messages.find(m=>m.files);
 assert.equal(visible.files[0].name,'fictional.txt');
 assert.equal(Object.hasOwn(visible.files[0],'localPath'),false);
 await worker('dot.ask-questions',{...bind(a),requestId:'file-ack',action:'ack',questionId:pending.questionId});
 const steerInput={...tuple(a),composer:1,requestId:'discard-direction',text:'remove this',attachments:[{name:'remove.txt',data:'MQ=='}]};
 const unwanted=await ownerCall('/owner/steer',steerInput);
 assert.equal(fs.readdirSync(path.join(root,'uploads')).length,2);
 await ownerCall('/owner/delete-steer',{...tuple(a),steerId:unwanted.steerId});
 assert.equal(fs.readdirSync(path.join(root,'uploads')).length,1);
 const steer=await ownerCall('/owner/steer',{...tuple(a),composer:1,requestId:'follow-direction',text:'follow this',attachments:[]});
 const picked=await worker('dot.ask-questions',{...bind(a),requestId:'follow-poll',action:'steer-poll'});
 assert.equal(picked.steer.id,steer.steerId);
 await worker('dot.ask-questions',{...bind(a),requestId:'follow-ack',action:'steer-ack',steerId:steer.steerId});
 console.log('Rust uploads: owner-only staging, deduplicated retry, safe public projection and removal passed.');
 const body={action:'create',body:{model:'neo/dots',input:'Return the test marker'}};
 await ownerCall('/owner/model',body,503);
 await worker('dot.ask-questions',{...bind(api),requestId:'online',action:'api-poll'});
 const response=await ownerCall('/owner/model',body,202);
 const {job}=await worker('dot.ask-questions',{...bind(api),requestId:'claim',action:'api-poll'});
 assert.equal(job.responseId,response.id);
 await worker('dot.report',{...bind(api),requestId:'api-report',api:{responseId:job.responseId,
  leaseId:job.leaseId,kind:'completed',text:'Test marker'}});
 const result=await ownerCall('/owner/model',{action:'get',id:response.id});
 assert.equal(result.output[0].content[0].text,'Test marker');
 console.log('Rust loopback smoke: auth, scoped owner/mobile views, text chat and model lease passed.');
}finally{
 if(child&&child.exitCode===null){child.kill();await once(child,'exit');}
 fs.rmSync(root,{recursive:true,force:true});
}
