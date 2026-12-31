import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {app,privateFile} from '../../_shared/test/harness.mjs';

test('owner-only scan job, result, privacy, rejection and deletion',async t=>{
 const s=await app('studio-live');t.after(async()=>{await s.stop();s.remove();});
 assert.equal((await s.get('api/status')).body.available,false);
 assert.equal((await s.ask('GET','guest/api/status')).status,404);
 assert.equal((await s.ask('GET','owner/api/status',undefined,'wrong')).status,401);
 const rt=path.join(s.home,'.neo/data/app/sprite-studio-gnm/runtime-gnm-v4');
 for(const f of ['manifest.json','glr/metadata.json','glr/model.tflite','gmr/metadata.json','gmr/model.tflite','shape/gnm_head.npz'])privateFile(path.join(rt,'weights',f),'fixture');
 // Fake the process only here; independently test genuine GNM with official synthetic samples.
 const runner=path.join(rt,'.venv/bin/python');
 privateFile(runner,`#!/bin/sh
 dir="$5"
 sleep 1
 printf '{"model":"fixture","vertices":3,"triangles":1,"rigged":false}' > "$dir/result.json"
 /usr/bin/printf 'glTF\\002\\000\\000\\000\\034\\000\\000\\0000000000000000000' > "$dir/head.glb"
 `);
 fs.chmodSync(runner,0o700);
 assert.equal((await s.get('api/status')).body.available,true);
 assert.equal((await s.post('api/generate',{samples:[{pose:'neutral',jpeg:'bad'}]})).status,422);
 const jpeg=Buffer.concat([Buffer.from([255,216]),Buffer.alloc(120),Buffer.from([255,217])]).toString('base64');
 assert.equal((await s.post('api/generate',{samples:[{pose:'smile',jpeg}]})).status,422);
 const started=await s.post('api/generate',{samples:[{pose:'neutral',jpeg}]});
 assert.equal(started.body.job.status,'running');
 const id=started.body.job.id,dir=path.join(s.files,'scans',id);
 assert.equal((await s.post('api/generate',{samples:[{pose:'neutral',jpeg}]})).status,409);
 for(let i=0;i<40&&(await s.get('api/status')).body.job.status==='running';i++) await new Promise(r=>setTimeout(r,100));
 const ready=(await s.get('api/status')).body.job;
 assert.equal(ready.status,'ready');
 assert.equal(fs.existsSync(path.join(dir,'0.jpg')),false);
 assert.equal(fs.existsSync(path.join(dir,'samples.json')),false);
 assert.equal((await s.get('media/'+id+'/head.glb')).file,path.join('scans',id,'head.glb'));
 assert.equal((await s.ask('GET','guest/media/'+id+'/head.glb')).status,404);
 assert.equal((await s.get('media/other/head.glb')).status,404);
 assert.equal((await s.post('api/forget',{})).body.job,null);
 assert.equal(fs.existsSync(dir),false);
});
