import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {app,privateFile} from '../../_shared/test/harness.mjs';

test('FaceFusion requires local readiness, owner consent and one bounded session',async t=>{
  const s=await app('studio-live');t.after(async()=>{await s.stop();s.remove();});
  const api='api/facefusion/';
  const jpeg=Buffer.concat([Buffer.from([255,216]),Buffer.alloc(120),Buffer.from([255,217])]).toString('base64');
  const initial=(await s.get(api+'status')).body;
  assert.equal(initial.available,false);
  assert.equal(initial.nodes.master.available,false);
  assert.equal(initial.nodes.work.available,false);
  assert.equal(initial.portraitAvailable,undefined);
  for(const node of ['master','work'])assert.equal((await s.post(api+'start',{jpeg,consent:true,node,engine:'portrait'})).status,422);
  assert.equal((await s.post(api+'start',{jpeg,consent:true,node:'invalid'})).status,422);
  assert.equal((await s.post(api+'start',{jpeg,consent:true})).status,503);
  assert.equal((await s.ask('GET','guest/'+api+'status')).status,404);
  const rt=path.join(s.home,'.neo/data/app/studio-live-facefusion/v3.5.4');
  fs.mkdirSync(path.join(rt,'upstream'),{recursive:true});
  privateFile(path.join(rt,'ready'),'a498f3d6182e318fdb0d9ec0f597f1a15b7a559d\n');
  const runner=path.join(rt,'.venv/bin/python');
  privateFile(runner,`#!/usr/bin/env node
const rl=require('node:readline').createInterface({input:process.stdin});
rl.on('line',line=>{const msg=JSON.parse(line);console.log(JSON.stringify(msg.op==='source'?{ok:true,model:'fixture',providers:['cpu']}:{ok:true,found:true,jpeg:msg.jpeg,ms:1}));});
`);
  fs.chmodSync(runner,0o700);
  const checked=(await s.get(api+'status')).body;
  if(checked.reason==='disk'){assert.equal(checked.available,false);assert.equal((await s.post(api+'start',{jpeg,consent:true})).status,503);t.diagnostic('Low disk readiness guard verified; worker lifecycle tested only with sufficient storage');return;}
  assert.equal(checked.available,true);
  assert.equal((await s.post(api+'start',{jpeg,consent:false})).status,422);
  assert.equal((await s.post(api+'start',{jpeg:'bad',consent:true})).status,422);
  const a=await s.post(api+'start',{jpeg,consent:true});assert.equal(a.status,200);assert.ok(a.body.id);assert.equal(a.body.engine,'facefusion');
  assert.equal((await s.post(api+'start',{jpeg,consent:true})).status,409);
  assert.equal((await s.post(api+'frame',{id:'other',jpeg})).status,410);
  const frame=await s.post(api+'frame',{id:a.body.id,jpeg});assert.equal(frame.status,200);assert.equal(frame.body.jpeg,jpeg);
  assert.equal((await s.post(api+'stop',{id:a.body.id})).status,200);
  assert.equal((await s.get(api+'status')).body.busy,false);
  assert.equal((await s.post(api+'frame',{id:a.body.id,jpeg})).status,410);
});
