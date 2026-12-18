import assert from 'node:assert/strict';
import {spawn,spawnSync} from 'node:child_process';
import {once} from 'node:events';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import {setTimeout} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {fresh,register} from '../../personal-seats/live/state.mjs';

const [store,native,legacy=fileURLToPath(new URL('../../personal-seats/live/server.mjs',import.meta.url))]=process.argv.slice(2);
assert.ok(store&&native);
const root=fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(),'neo-native-listener.')));
const service=path.join(root,'private');
const owner='1'.repeat(48),bridge='2'.repeat(48);
const lock=path.join(service,'live.lock');
const active=new Set();
const localCli=path.join(root,'neo-fixture');
const localListing=path.join(root,'skill-list.json');
const start=(bin,args)=>{
 const child=spawn(bin,args,{stdio:['ignore','pipe','pipe'],env:{...process.env,
  NEO_DOTS_SKILL_CLI:localCli,NEO_TEST_CATALOG:localListing
 }});
 active.add(child);
 return child;
};
async function stop(child,signal='SIGTERM'){
 if(child.exitCode===null&&child.signalCode===null){
  const done=once(child,'exit');child.kill(signal);await done;
 }
 active.delete(child);
}
async function free(){
 const listener=net.createServer().listen(0,'127.0.0.1');
 await once(listener,'listening');
 const {port}=listener.address();
 await new Promise((ok,fail)=>listener.close(e=>e?fail(e):ok()));
 return port;
}
async function ready(child,origin){
 for(let i=0;i<80;i++){
  assert.equal(child.exitCode,null,'listener exited before readiness');
  try{const response=await fetch(origin+'/health',{signal:AbortSignal.timeout(300)});if(response.ok)return;}catch{}
  await setTimeout(30);
 }
 assert.fail('listener did not become ready');
}
try{
 fs.mkdirSync(service,{mode:0o700});
 fs.mkdirSync(path.join(service,'uploads'),{mode:0o700});
 const skill=path.join(root,'SKILL.md');
 const ambiguous=path.join(root,'different','SKILL.md');
 fs.mkdirSync(path.dirname(ambiguous),{mode:0o700});
 fs.writeFileSync(skill,'# Fictional Skill',{mode:0o600});
 fs.writeFileSync(ambiguous,'# Another Skill',{mode:0o600});
 fs.writeFileSync(localListing,JSON.stringify([
  {name:'verified',path:skill,description:'A synthetic Skill description. Not listed.'},
  {name:'duplicate',path:skill,description:'First'},
  {name:'duplicate',path:ambiguous,description:'Second'}
 ]),{mode:0o600});
 fs.writeFileSync(localCli,'#!/bin/sh\n[ "$#" = 2 ] && [ "$1" = skill ] && [ "$2" = list ] || exit 1\nexec /bin/cat "$NEO_TEST_CATALOG"\n',{mode:0o700});
 const state=fresh();
 const {workers:[worker]}=register(state,{requestId:'seed',workers:Array.from({length:5},(_,i)=>({
  label:'Synthetic slot '+i,worker:'/root/native_fixture_'+i
 }))},Date.now());
 const snapshot=path.join(service,'history.json');
 fs.writeFileSync(snapshot,JSON.stringify(state),{mode:0o600});
 const run=spawnSync(store,['import',snapshot,path.join(service,'neos.db')],{encoding:'utf8'});
 assert.equal(run.status,0,run.stderr);
 const ownerPath=path.join(service,'owner.key');
 fs.writeFileSync(ownerPath,owner,{mode:0o600});
 fs.writeFileSync(path.join(service,'bridge.key'),bridge,{mode:0o600});
 const port=await free(), other=await free(), origin='http://127.0.0.1:'+port;
 const denied=(label,regex)=>{
  const result=spawnSync(native,[service,String(other)],{encoding:'utf8',timeout:2000});
  assert.equal(result.status,1,label+': '+result.stderr);
  assert.match(result.stderr,regex);
  assert.doesNotMatch(result.stderr,new RegExp(owner+'|'+bridge));
 };
 fs.chmodSync(ownerPath,0o644);
 denied('non-private key',/owner-private keys/i);
 assert.equal(fs.existsSync(lock),false);
 fs.chmodSync(ownerPath,0o600);
 const first=start(native,[service,String(port)]);
 const output=[];first.stdout.on('data',b=>output.push(String(b)));
 await ready(first,origin);
 denied('second native writer',/writer lock/i);
 const legacyDenied=spawnSync(process.execPath,[legacy,service,String(other)],{encoding:'utf8',timeout:2000});
 assert.equal(legacyDenied.status,1,legacyDenied.stderr);
 assert.match(legacyDenied.stderr,/EEXIST/);
 const post=async(route,body,headers={})=>fetch(origin+route,{
  method:'POST',headers:{'content-type':'application/json',...headers},body:JSON.stringify(body),
  signal:AbortSignal.timeout(1500)
 });
 const signIn=async()=>{
  const reply=await post('/owner/login',{key:owner},{origin});
  assert.equal(reply.status,200);
  return (await reply.json()).session;
 };
 const key1=await signIn();
 const catalogReply=await fetch(origin+'/owner/state',{headers:{authorization:'Seat '+key1}});
 assert.equal(catalogReply.status,200);
 const catalog=await catalogReply.json();
 assert.deepEqual(catalog.skills,['verified']);
 assert.equal(catalog.skillDescriptions.verified,'A synthetic Skill description.');
 assert.equal(JSON.stringify(catalog).includes(skill),false);
 const binding={seatId:worker.seatId,runId:worker.runId,requestId:'persist-native',action:'open',question:'A durable synthetic question'};
 assert.equal((await post('/private/tool',{name:'dot.ask-questions',arguments:binding},{authorization:'Dot '+owner})).status,401);
 const opened=await post('/private/tool',{name:'dot.ask-questions',arguments:binding},{authorization:'Dot '+bridge});
 assert.equal(opened.status,200);
 const {questionId}=await opened.json();
 assert.ok(questionId);
 await stop(first);
 assert.equal(fs.existsSync(lock),false);
 assert.equal(output.join(''),'');
 const second=start(native,[service,String(port)]);
 await ready(second,origin);
 assert.equal((await fetch(origin+'/owner/state',{headers:{authorization:'Seat '+key1}})).status,401);
 const key2=await signIn();
 assert.notEqual(key2,key1);
 const retry=await post('/private/tool',{name:'dot.ask-questions',arguments:binding},{authorization:'Dot '+bridge});
 assert.equal(retry.status,409,'legacy restart marks the HTTP worker disconnected');
 const resumed={seatId:worker.seatId,runId:worker.runId,requestId:'persist-poll',action:'poll',questionId};
 const replay=await post('/private/tool',{name:'dot.ask-questions',arguments:resumed},{authorization:'Dot '+bridge});
 assert.equal(replay.status,200);
 assert.equal((await replay.json()).questionId,questionId);
 const answer=await post('/owner/answer',{seatId:worker.seatId,slot:worker.slot,generation:worker.generation,questionId,
  composer:1,attachments:[],answer:'/verified a synthetic test'}, {origin,authorization:'Seat '+key2});
 assert.equal(answer.status,200,await answer.text());
 const collected=await post('/private/tool',{name:'dot.ask-questions',arguments:resumed},{authorization:'Dot '+bridge});
 assert.equal(collected.status,200);
 assert.equal((await collected.json()).answer,'【user require use skill ('+skill+')】\na synthetic test');
 await stop(second);
 const currentNode=start(process.execPath,[legacy,service,String(port)]);
 await ready(currentNode,origin);
 denied('legacy writer active',/writer lock/i);
 await stop(currentNode);
 assert.equal(fs.existsSync(lock),false);
 const third=start(native,[service,String(port)]);
 await ready(third,origin);
 await stop(third,'SIGKILL');
 assert.equal(fs.existsSync(lock),true);
 denied('abrupt death fails closed',/writer lock/i);
 assert.match(fs.readFileSync(lock,'utf8'),/"backend":"rust"/);
 console.log('Native startup verified: private keys, exclusive writer across Node and Rust, exact restart replay, and fail-closed abrupt restart.');
}finally{
 for(const child of active)await stop(child);
 fs.rmSync(root,{force:true,recursive:true});
}
