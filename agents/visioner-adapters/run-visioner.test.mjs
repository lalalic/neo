import test from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,writeFileSync,readFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {runVisioner,resolveMarkcutProfile} from './run-visioner.mjs';

test('fresh inference defaults to Bailian, preserves exact context and honors inference disabled',async t=>{
 const folder=mkdtempSync(join(tmpdir(),'shared-visioner-'));t.after(()=>rmSync(folder,{recursive:true,force:true}));
 writeFileSync(join(folder,'a.mov'),'fixture');
 const calls=[];const execute=async args=>{
   calls.push(args);
   writeFileSync(join(folder,'metadata.json'),JSON.stringify({'a.mov':{normalized:null,_visionProfile:'product-bailian',orientation:{status:'upright'},perception:{desc:'test',speechStatus:'no-audio',subtitle:null,segments:{'0to1000':{description:'test'}}}}}));
 };
 const base={folder,execute,contextText:'context with ` and $()'};
 await assert.rejects(runVisioner({...base,allowInference:false}),/inference was disabled/);
 assert.equal(calls.length,0);
 const r=await runVisioner(base);
 assert.deepEqual(calls[0],['markcut','vision',folder,'--segment-instruct',base.contextText,'--profile',resolveMarkcutProfile('product-bailian')]);
 assert.equal(r.markcut.invoked,true);
 assert.equal((await runVisioner(base)).markcut.reused,true);
 assert.equal(calls.length,1);
});

test('Visioner rejects prototype; product profile preserves authorized direct overrides',async t=>{
 const folder=mkdtempSync(join(tmpdir(),'shared-visioner-profile-'));t.after(()=>rmSync(folder,{recursive:true,force:true}));
 writeFileSync(join(folder,'a.png'),'fixture');
 const calls=[];const execute=async args=>{
  calls.push(args);writeFileSync(join(folder,'metadata.json'),JSON.stringify({'a.png':{normalized:null,orientation:{status:'upright'},perception:{desc:'test'}}}));
 };
 const path=resolveMarkcutProfile('product'), config=JSON.parse(readFileSync(path,'utf8'));
 assert.match(config.itt,/agents-relay infer.*--capability vision --input \{input\} --prompt \{prompt_quoted\}/);
 assert.match(config.agent,/agents-relay.*infer.*text.*json.*--prompt \{prompt\}/);
 assert.equal(config.extends,undefined); assert.match(config.stt,/--model turbo/);
 const prototype=JSON.parse(readFileSync(resolveMarkcutProfile('prototype'),'utf8'));
 assert.equal(prototype.extends,'prototype');
 assert.equal(prototype.itt,config.itt); assert.equal(prototype.agent,config.agent);
 for(const inherited of ['tts','vtt','tti','ttv','editCli'])assert.equal(Object.hasOwn(config,inherited),false);
 await assert.rejects(runVisioner({folder,execute,profile:'prototype'}),/requires the product/);
 assert.equal(calls.length,0);
 const options={adapterCommand:['local-vision'],agentCommand:'local-agent {prompt}'};
 await runVisioner({folder,execute,...options});
 assert.deepEqual(calls.at(-1),['markcut','vision',folder,'--profile',path,'--itt',"'local-vision' --input {input} --prompt {prompt_quoted}",'--vtt',"'local-vision' --input {input} --prompt {prompt_quoted} --sample-interval {sample_interval}",'--agent',options.agentCommand]);
});

test('implicit default reuses previously prepared legacy metadata, explicit Bailian requests a new route',async t=>{
 const folder=mkdtempSync(join(tmpdir(),'shared-visioner-reuse-'));t.after(()=>rmSync(folder,{recursive:true,force:true}));
 writeFileSync(join(folder,'a.png'),'fixture');
 writeFileSync(join(folder,'metadata.json'),JSON.stringify({'a.png':{normalized:null,orientation:{status:'upright'},perception:{desc:'legacy evidence'}}}));
 const calls=[];const execute=async args=>{calls.push(args);};
 assert.equal((await runVisioner({folder,execute})).markcut.reused,true);
 await assert.rejects(runVisioner({folder,execute,profile:'product-bailian',allowInference:false}),/inference was disabled/);
 assert.equal(calls.length,0);
});

test('explicit inputQuality requires matching evidence and proxy receipt; omission reuses existing evidence',async t=>{
 const folder=mkdtempSync(join(tmpdir(),'visioner-quality-'));t.after(()=>rmSync(folder,{recursive:true,force:true}));
 const path=join(folder,'metadata.json');writeFileSync(join(folder,'a.png'),'source');
 const metadata=quality=>({'a.png':{normalized:null,_normalizedQuality:quality,_visionInputQuality:quality,_visionProfile:'product-bailian',orientation:{status:'upright'},perception:{desc:'observed'}}});
 writeFileSync(path,JSON.stringify(metadata('low')));let calls=0;
 const execute=async args=>{calls++;assert.equal(args[args.indexOf('--input-quality')+1],'high');writeFileSync(path,JSON.stringify(metadata('high')));};
 assert.equal((await runVisioner({folder,execute})).markcut.reused,true);
 await assert.rejects(runVisioner({folder,execute,inputQuality:'high',allowInference:false}),/inference was disabled/);
 assert.equal((await runVisioner({folder,execute,inputQuality:'high'})).markcut.invoked,true);
 assert.equal((await runVisioner({folder,execute,inputQuality:'high'})).markcut.reused,true);
 assert.equal(calls,1);
 await assert.rejects(runVisioner({folder,execute,inputQuality:'ultra'}),/Invalid Visioner inputQuality/);
});
