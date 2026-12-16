import test from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,mkdirSync,writeFileSync,readFileSync,statSync,existsSync,rmSync,chmodSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {spawn,spawnSync} from 'node:child_process';
import {createServer} from 'node:net';
import {setTimeout as delay} from 'node:timers/promises';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {reusableFixtureImage} from '../services/compute/e2e/reuse.mjs';
import {gatewayCredentialReady} from '../services/compute/e2e/gateway-prereq.mjs';
const root=resolve(fileURLToPath(new URL('..',import.meta.url)));
const fixture=join(root,'services/compute/e2e/fixture.mjs');
const runner=join(root,'services/compute/e2e/run.mjs');
function temp(){return mkdtempSync(join(tmpdir(),'neo-gpu-fixture-test-'));}
async function ephemeralPort(){return new Promise((resolve,reject)=>{const s=createServer();s.on('error',reject);
  s.listen(0,'127.0.0.1',()=>{const port=s.address().port;s.close(()=>resolve(port));});});}

test('one tiny Dockerfile declares the same Node fixture for batch and web',()=>{
  const file=readFileSync(join(root,'services/compute/e2e/Dockerfile'),'utf8');
  assert.match(file,/FROM node:22-bookworm-slim/);
  assert.match(file,/CMD \["node", "\/app\/fixture.mjs"\]/);
  assert.doesNotMatch(file.split('\n').filter(line=>!line.trim().startsWith('#')).join('\n'),/cuda|pytorch|pip install/i);
});

test('immutable E2E images can be reused after unrelated provider changes',()=>{
  const git=(...args)=>spawnSync('git',['-C',root,...args],{encoding:'utf8'}).stdout.trim();
  const head=git('rev-parse','HEAD');
  const plan={mode:'batch',appPort:7860,commit:head};
  const saved={published:true,mode:'batch',appPort:7860,
    image:'ghcr.io/lalalic/neo-gpu:sha-abcdef123456',sourceCommit:head};
  assert.equal(reusableFixtureImage(saved,plan,root),true);
  assert.equal(reusableFixtureImage({...saved,published:false},plan,root),false);
  assert.equal(reusableFixtureImage({...saved,sourceCommit:'z'.repeat(40)},plan,root),false);
  assert.equal(reusableFixtureImage({...saved,mode:'web'},plan,root),false);
});

test('local batch fixture writes a verifiable result without renting GPU',()=>{
  const dir=temp(),input=join(dir,'input'),output=join(dir,'output');
  try{
    mkdirSync(input);mkdirSync(output);
    const request={requestId:'local_e2e_123456',text:'hello neo test ✅'};
    writeFileSync(join(input,'request.json'),JSON.stringify(request));
    const run=spawnSync(process.execPath,[fixture],{encoding:'utf8',env:{...process.env,
      NEO_GPU_MODE:'batch',NEO_GPU_INPUT_DIR:input,NEO_GPU_OUTPUT_DIR:output}});
    assert.equal(run.status,0,run.stderr);
    const result=JSON.parse(readFileSync(join(output,'result.json'),'utf8'));
    assert.deepEqual(result,{signature:'neo-gpu-e2e-v1',mode:'batch',requestId:request.requestId,
      textSha256:createHash('sha256').update(request.text).digest('hex'),bytes:Buffer.byteLength(request.text)});
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('local web fixture serves authenticated-proxy proof endpoint without GPU',async()=>{
  const port=await ephemeralPort();
  const app=spawn(process.execPath,[fixture],{env:{...process.env,NEO_GPU_MODE:'web',NEO_GPU_APP_PORT:String(port)},stdio:'ignore'});
  try{
    let response;for(let i=0;i<70;i++){
      try{response=await fetch(`http://127.0.0.1:${port}/api/echo?nonce=hello`);if(response.ok)break;}catch{}
      await delay(60);
    }
    assert.equal(response?.status,200);
    assert.deepEqual(await response.json(),{signature:'neo-gpu-e2e-v1',mode:'web',path:'/api/echo',
      query:'hello',hasProviderToken:false,hasNeoCookie:false});
    const html=await(await fetch(`http://127.0.0.1:${port}/`)).text();
    assert.match(html,/Neo GPU E2E WEB PASS/);
  }finally{app.kill('SIGTERM');await delay(80);}
});

test('live web E2E refuses an absent or world-readable gateway credential file',()=>{
  const home=temp(),cache=join(home,'.cache','huggingface');
  try{
    assert.equal(gatewayCredentialReady(home),false);
    mkdirSync(cache,{recursive:true,mode:0o700});
    const file=join(cache,'token');
    writeFileSync(file,'hf_fake_fixture_012345678901234567890123456789',{mode:0o600});
    assert.equal(gatewayCredentialReady(home),true);
    chmodSync(file,0o644);
    assert.equal(gatewayCredentialReady(home),false);
  }finally{rmSync(home,{recursive:true,force:true});}
});

test('reusable runner defaults to no-spend and requires both explicit live approvals',()=>{
  const dry=spawnSync(process.execPath,[runner],{cwd:root,encoding:'utf8',timeout:30000});
  assert.equal(dry.status,0,dry.stderr);
  assert.match(dry.stdout,/dry_run_pass/);
  assert.doesNotMatch(dry.stdout,/hf_job_created|web_start/);
  for(const opt of ['--live','--allow-spend','--build']){
    const rejected=spawnSync(process.execPath,[runner,opt],{cwd:root,encoding:'utf8',timeout:30000});
    assert.equal(rejected.status,2);
    assert.match(rejected.stderr,/BOTH --live and --allow-spend/);
  }
});
