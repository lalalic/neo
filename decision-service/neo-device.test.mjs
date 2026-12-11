import {test} from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import {issue,claim,revoke} from './neo-device.mjs';

async function context(run){
 const dir=fs.mkdtempSync(path.join(os.tmpdir(),'neo-device-test-'));
 try{return await run(dir)}finally{fs.rmSync(dir,{recursive:true,force:true})}
}
test('invite and claim never transmit the device private key or overwrite it',async()=>{
 await context(async dir=>{
  const root=path.join(dir,'root'),inviteFile=path.join(dir,'invite'),identity=path.join(dir,'device','api-key');
  fs.writeFileSync(root,'a'.repeat(64),{mode:0o600});
  const ticket='b'.repeat(64),seen=[];
  const fetcher=async(url,options)=>{
   seen.push({url,options});
   const kind=url.split('/').at(-1);
   if(kind==='invite')return Response.json({invite:ticket,expires_in:600,label:'node01'});
   if(kind==='enroll')return Response.json({enrolled:true,label:'node01',id:'personal-node01'});
   throw Error('unexpected route');
  };
  const result=await issue({label:'node01',out:inviteFile,root,fetcher});
  assert.equal(result.expires_in,600);
  assert.equal(fs.statSync(inviteFile).mode&0o777,0o600);
  const enrolled=await claim({inviteFile,identity,fetcher});
  assert.equal(enrolled.enrolled,true);
  const privateKey=fs.readFileSync(identity,'utf8').trim();
  assert.equal(privateKey.length,64);
  assert.equal(fs.statSync(identity).mode&0o777,0o600);
  assert.equal(fs.existsSync(inviteFile),false);
  assert.equal(JSON.parse(seen[1].options.body).keyHash,crypto.createHash('sha256').update(privateKey).digest('hex'));
  assert.ok(!seen[1].options.body.includes(privateKey));
  await assert.rejects(claim({inviteFile,identity,fetcher}),/already has an identity/);
  assert.equal(seen.length,2);
 });
});
test('failed claim retains pending key and ticket for identical retry',async()=>{
 await context(async dir=>{
  const inviteFile=path.join(dir,'invite'),identity=path.join(dir,'identity','api-key');
  fs.writeFileSync(inviteFile,'b'.repeat(64),{mode:0o600});
  let fail=true;
  const seen=[];
  const fetcher=async(_url,options)=>{
   seen.push(JSON.parse(options.body).keyHash);
   if(fail)return Response.json({error:'temporary'},{status:503});
   return Response.json({enrolled:true,label:'node02',id:'personal-node02'});
  };
  await assert.rejects(claim({inviteFile,identity,fetcher}),/HTTP 503/);
  assert.equal(fs.existsSync(inviteFile),true);
  assert.equal(fs.existsSync(identity),false);
  assert.equal(fs.existsSync(path.join(dir,'identity','.pending-api-key')),true);
  fail=false;
  await claim({inviteFile,identity,fetcher});
  assert.equal(seen[0],seen[1]);
 });
});
test('revoke never accepts an unregistered owner key shape',async()=>{
 await context(async dir=>{
  const root=path.join(dir,'root');
  fs.writeFileSync(root,'bad',{mode:0o600});
  await assert.rejects(revoke({label:'node01',root,fetcher:()=>assert.fail('network called')}),/Invalid/);
 });
});
