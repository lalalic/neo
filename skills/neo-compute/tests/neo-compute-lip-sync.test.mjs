import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync, mkdtempSync, writeFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {execFileSync} from 'node:child_process';
import {imagePlan, nativeCli, root} from '../e2e/native-cli.mjs';
const dockerfile='skills/neo-compute/examples/lip-sync/Dockerfile';

test('lip-sync uses immutable CUDA base and a one-shot GPU CMD',()=>{
  const src=readFileSync(join(root,dockerfile),'utf8');
  assert.match(src,/^FROM --platform=linux\/amd64 ghcr\.io\/lalalic\/neo-openspline@sha256:[0-9a-f]{64}$/m);
  assert.match(src,/^CMD \["\/opt\/openspline\/\.venv\/bin\/python", "\/opt\/neo-lip-sync\/inference\.py"\]$/m);
  assert.doesNotMatch(src,/^ENTRYPOINT|--backend test/m);
});
test('generic Compute builds and plans both providers without spending or uploading',()=>{
  const plan=imagePlan({dockerfile,mode:'batch',name:'lip-sync'});
  assert.equal(plan.name,'lip-sync');assert.equal(plan.mode,'batch');assert.equal(plan.dockerfile,dockerfile);
  const d=mkdtempSync(join(tmpdir(),'neo-lipsync-plan-'));
  try {
    const portrait=join(d,'portrait.png'),audio=join(d,'speech.wav'),result=join(d,'result.mp4');
    writeFileSync(portrait,'dry-run input only');writeFileSync(audio,'dry-run input only');
    for(const provider of ['hf','vast']) {
      const run=JSON.parse(execFileSync(nativeCli,['compute','run','--image',plan.image,'--provider',provider,'--input',`portrait.png=${portrait}`,'--input',`speech.wav=${audio}`,'--output',`result.mp4=${result}`,'--dry-run'],{cwd:root,encoding:'utf8',env:{...process.env,NEO_HARNESS_ROOT:root,NEO_COMPUTE_REGISTRY_FILE:join(d,'services.json')}}));
      assert.equal(run.provider,provider);assert.equal(run.mode,'dry_run');assert.equal(run.allowSpend,false);assert.equal(run.allowUpload,false);
      assert.deepEqual(run.inputs.map(x=>x.name),['portrait.png','speech.wav']);assert.equal(run.outputs[0].name,'result.mp4');
    }
  } finally {rmSync(d,{recursive:true,force:true});}
});

test('hosted workflow accepts the native build correlation ID, retains the legacy ID, rejects malformed IDs',()=>{
  const src=readFileSync(join(root,'.github/workflows/neo-compute-image.yml'),'utf8');
  const validation=src.split('\n').map(x=>x.trim()).find(x=>x.startsWith('[[ "$BUILD_ID" =~ '));
  assert.ok(validation);
  for(const id of ['ncompute-1797963049206-3cd2f3005444f11a62','ngpu-123-abc']) {
    execFileSync('bash',['-c',validation],{env:{...process.env,BUILD_ID:id}});
  }
  assert.throws(()=>execFileSync('bash',['-c',validation],{env:{...process.env,BUILD_ID:'wrong-id'}}));
});
