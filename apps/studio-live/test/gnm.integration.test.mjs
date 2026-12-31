import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {app} from '../../_shared/test/harness.mjs';

const home=process.env.NEO_GNM_TEST_HOME;
test('real local GNM: four official synthetic samples to self-contained rigged GLB', {skip:!home,timeout:210000},async t=>{
 const rt=path.join(home,'data/app/sprite-studio-gnm/runtime-gnm-v4');
 const fixtures=path.join(rt,'upstream/gnm/prediction/fitter/sample_data/same_person_images/set_01');
 const s=await app('studio-live',{env:{NEO_HOME:home}});
 t.after(async()=>{await s.stop();s.remove();});
 assert.equal((await s.get('api/status')).body.available,true);
 const poses=['neutral','blink','jawOpen','smile'];
 const samples=poses.map((pose,i)=>({pose,jpeg:fs.readFileSync(path.join(fixtures,'image_0'+(i+1)+'.jpg')).toString('base64')}));
 const started=await s.post('api/generate',{samples});
 assert.equal(started.body.job.status,'running',JSON.stringify(started.body));
 const id=started.body.job.id;
 let ready;
 for(let i=0;i<200;i++){
   ready=(await s.get('api/status')).body.job;
   if(ready.status!=='running')break;
   await new Promise(r=>setTimeout(r,1000));
 }
 assert.equal(ready.status,'ready',JSON.stringify(ready));
 assert.equal(ready.report.vertices,17821);assert.equal(ready.report.triangles,35324);
 assert.equal(ready.report.accepted_frames,4);
 assert.equal(ready.report.rigged,true); // Nonzero deltas only; semantics require actual owner calibration.
 const media=await s.get('media/'+id+'/head.glb');
 assert.equal(media.status,200);
 assert.equal(media.file,path.join('scans',id,'head.glb'));
 const file=path.join(s.files,media.file);
 const binary=fs.readFileSync(file),length=binary.readUInt32LE(12);
 assert.equal(binary.toString('ascii',0,4),'glTF');assert.equal(binary.readUInt32LE(8),binary.length);
 const doc=JSON.parse(binary.subarray(20,20+length).toString('utf8'));
 assert.deepEqual(doc.meshes[0].extras.targetNames,['blink','jawOpen','smile']);
 assert.equal(doc.meshes[0].primitives[0].targets.length,3);
 assert.equal(doc.accessors[0].count,17821);
 assert.ok(doc.buffers.every(b=>!b.uri));
 const folder=path.dirname(file);
 assert.deepEqual(fs.readdirSync(folder).sort(),['head.glb','identity.npz','result.json']);
 assert.equal((await s.ask('GET','guest/media/'+id+'/head.glb')).status,404);
 assert.equal((await s.post('api/forget',{})).body.job,null);
 assert.equal(fs.existsSync(folder),false);
 console.log(JSON.stringify({report:ready.report,glbBytes:binary.length,rawInputsDeleted:true}));
});
