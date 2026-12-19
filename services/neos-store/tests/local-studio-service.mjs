import {legacyModule} from './legacy-release.mjs';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {spawn, spawnSync} from 'node:child_process';
import {once} from 'node:events';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';

const [store,native]=process.argv.slice(2);
assert.ok(store&&native);
const {fresh,register}=await legacyModule('state.mjs');
const root=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'neos-studio-fixture.')));
const owner='1'.repeat(48),bridge='2'.repeat(48),endpoint='/owner/sprite-concepts';
const listener=net.createServer().listen(0,'127.0.0.1');
await once(listener,'listening');
const port=listener.address().port,origin='http://127.0.0.1:'+port;
await new Promise((ok,fail)=>listener.close(e=>e?fail(e):ok()));
let service;
const halt=async()=>{
 if(service && service.exitCode===null && service.signalCode===null){
  const done=once(service,'exit');
  service.kill('SIGTERM'); await done;
 }
};
const start=async enabled=>{
 let err='';
 service=spawn(native,[root,String(port)],{env:{...process.env,NEOS_ENABLE_LOCAL_STUDIO:enabled?'1':'0'}});
 service.stderr.on('data',v=>{err+=v;});
 for(let i=0;i<80;i++){
  assert.equal(service.exitCode,null,err);
  try { if((await fetch(origin+'/health',{signal:AbortSignal.timeout(100)})).ok)return; } catch{}
  await delay(40);
 }
 assert.fail('No fixture service: '+err);
};
const post=async(route,body,headers={})=>{
 const r=await fetch(origin+route,{method:'POST',headers:{'content-type':'application/json',...headers},
  body:JSON.stringify(body),signal:AbortSignal.timeout(2000)});
 return [r.status,await r.json()];
};
let session;
const login=async()=>{const [code,r]=await post('/owner/login',{key:owner},{origin});assert.equal(code,200);session=r.session;};
const ownerPost=(route,args)=>post(route,args,{origin,authorization:'Seat '+session});
const tool=(name,args)=>post('/private/tool',{name,arguments:args},{authorization:'Dot '+bridge});
const png=w=>{
 const bytes=Buffer.alloc(45);
 Buffer.from('89504e470d0a1a0a','hex').copy(bytes);
 bytes.writeUInt32BE(13,8); bytes.write('IHDR',12);
 bytes.writeUInt32BE(w,16); bytes.writeUInt32BE(w,20);
 return bytes;
};
try{
 fs.chmodSync(root,0o700); fs.mkdirSync(path.join(root,'uploads'),{mode:0o700});
 const state=fresh();
 const {workers}=register(state,{requestId:'fixture',workers:Array.from({length:5},(_,i)=>({
   label:'Synthetic '+i,worker:'/root/synthetic_'+i
 }))},Date.now());
 const [w,other]=workers;
 const scope={seatId:w.seatId,runId:w.runId};
 const request={action:'generate',pngBase64:png(480).toString('base64')};
 const status=responseId=>ownerPost(endpoint,{action:'status',responseId});
 fs.writeFileSync(path.join(root,'history.json'),JSON.stringify(state),{mode:0o600});
 fs.writeFileSync(path.join(root,'owner.key'),owner,{mode:0o600});
 fs.writeFileSync(path.join(root,'bridge.key'),bridge,{mode:0o600});
 const loaded=spawnSync(store,['import',path.join(root,'history.json'),path.join(root,'neos.db')],{encoding:'utf8'});
 assert.equal(loaded.status,0,loaded.stderr);

 await start(false); await login();
 assert.equal((await ownerPost(endpoint,request))[0],404);
 await halt(); await start(true); await login();
 assert.equal((await post(endpoint,request,{origin}))[0],401);
 assert.equal((await post(endpoint,request,{origin,authorization:'Dot '+bridge}))[0],401);
 assert.equal((await post(endpoint,request,{origin:'https://example.test',authorization:'Seat '+session}))[0],403);
 assert.equal((await ownerPost(endpoint,{...request,pngBase64:png(481).toString('base64')}))[0],422);
 assert.equal((await ownerPost('/owner/model',{action:'create',body:{model:'neo/dots',input:'fixture',spritePhoto:true}}))[0],422);
 assert.equal((await ownerPost('/owner/mode',{seatId:w.seatId,slot:w.slot,generation:w.generation,mode:'api'}))[0],200);
 const poll=()=>tool('dot.ask-questions',{...scope,requestId:'fixture-poll',action:'api-poll'});
 assert.equal((await poll())[1].status,'api-idle');

 const clientDraft={...request,action:'prepare',instructions:'A newly released watercolor treatment',
  requestKey:'5b9a41e4-3b59-4c69-9277-c87abf1ca8eb'};
 const [clientCode,client]=await ownerPost(endpoint,clientDraft);
 assert.equal(clientCode,200);
 assert.match(client.input,/^A newly released watercolor treatment Read the absolute photo path/);
 assert.doesNotMatch(client.input,/Create one full-body/);
 assert.equal((await ownerPost(endpoint,{...clientDraft,instructions:'retargeted'}))[0],409);
 assert.equal((await ownerPost(endpoint,{...clientDraft,visualStyle:'pixel'}))[0],422);
 assert.equal((await ownerPost(endpoint,{...clientDraft,instructions:'x'.repeat(8001)}))[0],422);
 assert.equal((await poll())[1].status,'api-idle');

 // A selected-file preparation is not a model request. Submit the same
 // ordinary Responses body only after the scope has been minted by Studio.
 const ownerGenerate={...request,action:'prepare',visualStyle:'pixel',requestKey:'edcebe2a-7d1f-4ca4-8245-a0aa96d40920'};
 const [preparedCode,prepared]=await ownerPost(endpoint,ownerGenerate);
 assert.equal(preparedCode,200);
 assert.deepEqual(Object.keys(prepared).sort(),['input','key']);
 assert.match(prepared.input,/Keep the person recognizable/);
 assert.match(prepared.input,/64-by-64 design grid/);
 assert.equal((await ownerPost(endpoint,{...ownerGenerate,visualStyle:'storybook'}))[0],409);
 assert.equal((await ownerPost(endpoint,{...ownerGenerate,visualStyle:'custom',customStyle:'x'.repeat(401)}))[0],422);
 assert.deepEqual((await ownerPost(endpoint,ownerGenerate))[1],prepared);
 const alternate=png(480); alternate[44]=1;
 assert.equal((await ownerPost(endpoint,{...ownerGenerate,pngBase64:alternate.toString('base64')}))[0],409);
 assert.equal((await poll())[1].status,'api-idle');
 const standard={action:'create',key:prepared.key,body:{model:'neo/dots',input:prepared.input,stream:false}};
 assert.equal((await ownerPost('/owner/model',{...standard,body:{...standard.body,input:'different'}}))[0],409);
 assert.equal((await ownerPost('/owner/model',{action:'create',body:{...standard.body,referenceAuthorization:{}}}))[0],422);
 const [standardCode,standardReceipt]=await ownerPost('/owner/model',standard);
 assert.equal(standardCode,202);
 const standardID=standardReceipt.id;
 assert.equal((await ownerPost('/owner/model',standard))[1].id,standardID);
 const delivered=(await poll())[1].job;
 assert.equal(delivered.input,prepared.input);
 assert.equal(delivered.responseId,standardID);
 assert.ok(!Object.hasOwn(delivered,'photo')&&!Object.hasOwn(delivered,'concept'));
 const allowed=delivered.referenceAuthorization;
 assert.equal(allowed.responseId,standardID);
 assert.equal(allowed.provider,'openai-imagegen');
 assert.equal(allowed.action,'openai-concept-generate-v1');
 assert.match(allowed.styleFingerprint,/^[a-f0-9]{64}$/);
 assert.equal(createHash('sha256').update(fs.readFileSync(allowed.sourcePath)).digest('hex'),allowed.sha256);
 assert.ok(delivered.input.includes(allowed.sourcePath)&&delivered.input.includes(allowed.outputPath));
 const standardBytes=png(154);
 fs.writeFileSync(allowed.outputPath,standardBytes,{mode:0o600,flag:'wx'});
 const standardResult={output_path:allowed.outputPath,mime_type:'image/png',width:154,height:154,
  sha256:createHash('sha256').update(standardBytes).digest('hex')};
 assert.equal((await tool('dot.report',{...scope,requestId:'standard-finish',api:{
  kind:'completed',leaseId:delivered.leaseId,responseId:standardID,text:JSON.stringify(standardResult)}}))[0],200);
 const [,genericResult]=await ownerPost('/owner/model',{action:'get',id:standardID});
 assert.deepEqual(JSON.parse(genericResult.output[0].content[0].text),standardResult);
 const [standardPreviewCode,standardPreview]=await status(standardID);
 assert.equal(standardPreviewCode,200);
 assert.deepEqual(Buffer.from(standardPreview.previewPNG,'base64'),standardBytes);
 assert.equal(standardPreview.approved,false);
 assert.equal(fs.existsSync(allowed.sourcePath),false);
 assert.equal(fs.existsSync(allowed.outputPath),false);
 assert.deepEqual((await ownerPost(endpoint,ownerGenerate))[1],prepared);
 assert.equal((await ownerPost('/owner/model',standard))[1].id,standardID);

 assert.equal((await ownerPost(endpoint,{...ownerGenerate,visualStyle:'comic'}))[0],409);
 const [badPrepareCode,badPrepare]=await ownerPost(endpoint,{...request,action:'prepare'});
 assert.equal(badPrepareCode,200);
 const [,badResponse]=await ownerPost('/owner/model',{...standard,key:badPrepare.key,
  body:{...standard.body,input:badPrepare.input}});
 const badJob=(await poll())[1].job;
 const badAuth=badJob.referenceAuthorization;
 fs.writeFileSync(badAuth.outputPath,standardBytes,{mode:0o600,flag:'wx'});
 assert.equal((await tool('dot.report',{...scope,requestId:'standard-wrong-digest',api:{
  kind:'completed',leaseId:badJob.leaseId,responseId:badResponse.id,
  text:JSON.stringify({...standardResult,output_path:badAuth.outputPath,sha256:'0'.repeat(64)})}}))[0],200);
 assert.equal((await status(badResponse.id))[0],422);
 assert.equal((await ownerPost(endpoint,{action:'cancel',responseId:badResponse.id}))[0],200);
 assert.equal(fs.existsSync(badAuth.sourcePath),false);
 assert.equal(fs.existsSync(badAuth.outputPath),false);

 const [code,receipt]=await ownerPost(endpoint,request);
 assert.equal(code,202);
 assert.deepEqual(Object.keys(receipt).sort(),['id','status']);
 const id=receipt.id;
 const [pollCode,{job}]=await poll();
 assert.equal(pollCode,200); assert.equal(job.responseId,id);
 assert.equal(job.photo.size,45);
 assert.equal(job.concept.completeText,'neo-sprite-openai-2d-staged-v1');
 for(const p of [job.photo.localPath,job.concept.outputLocalPath])assert.ok(p.startsWith(root+'/'));
 const args={...scope,requestId:'fixture-complete',api:{kind:'completed',leaseId:job.leaseId,responseId:id,text:job.concept.completeText}};
 assert.equal((await tool('dot.report',args))[0],409);
 const artifactBytes=png(128);
 fs.writeFileSync(job.concept.outputLocalPath,artifactBytes,{mode:0o600,flag:'wx'});
 assert.notEqual((await tool('dot.report',{...args,seatId:other.seatId,runId:other.runId}))[0],200);
 assert.equal((await tool('dot.report',args))[1].status,'completed');
 assert.equal((await tool('dot.report',args))[1].duplicate,true);
 assert.equal(fs.existsSync(job.photo.localPath),false);
 const [statusCode,preview]=await status(id);
 assert.equal(statusCode,200);
 assert.deepEqual(Buffer.from(preview.previewPNG,'base64'),artifactBytes);
 assert.equal(preview.approved,false);
 const approval={action:'approve',responseId:id,artifactId:preview.artifactId,sha256:preview.sha256};
 assert.equal((await ownerPost(endpoint,{...approval,sha256:'7'.repeat(64)}))[0],409);
 assert.equal((await ownerPost(endpoint,approval))[1].status,'owner-approved-2d');
 assert.equal((await status(id))[1].approved,true);
 const [,orphan]=await ownerPost(endpoint,request);
 await halt(); await start(true); await login();
 assert.equal((await status(orphan.id))[1].status,'cancelled');
 assert.equal((await status(id))[0],404);
 console.log('Studio HTTP fixture passed: one standard prompt, trusted scoped reference, exact output/digest, legacy rolling compatibility, owner auth, private preview, approval and cancellation.');
}finally{
 await halt(); fs.rmSync(root,{recursive:true,force:true});
}
