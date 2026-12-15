import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,mkdirSync,writeFileSync,readFileSync,existsSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {migrateExports} from '../migrate-markcut-exports.mjs';

test('offline cutover preserves bytes in private backup, assets and revision identity',()=>{
 const app=mkdtempSync(join(tmpdir(),'markcut-cutover-'));
 try{
  const old=join(app,'exports','_neoy','markcut'),next=join(app,'exports','markcut');
  const backup=join(app,'migration-backups','fixture');
  mkdirSync(join(old,'cache'),{recursive:true});mkdirSync(join(old,'generated'),{recursive:true});mkdirSync(join(old,'player'));
  writeFileSync(join(app,'deployment.json'),JSON.stringify({tunnelMode:'named',publicHostname:'my.neo.qili2.com'}));
  writeFileSync(join(app,'file-mounts.json'),JSON.stringify({demo:'/tmp/demo'}));
  const bytes=JSON.stringify({id:'same-id',src:'https://neoy.qili2.com/files/_neoy/markcut/generated/a.wav',other:'https://other.example/files/demo/a.wav'});
  writeFileSync(join(old,'cache','a.json'),bytes);writeFileSync(join(old,'generated','a.wav'),'unchanged media');writeFileSync(join(old,'player','old.js'),'old player');
  const plan=migrateExports({app});assert.equal(plan.cacheLegacyOriginCount,1);assert.equal(plan.changed,1);assert.equal(plan.unresolved,0);
  assert.deepEqual(migrateExports({app,apply:true,backup}),plan);
  assert.equal(existsSync(join(app,'exports','_neoy')),false);
  const data=JSON.parse(readFileSync(join(next,'cache','a.json'),'utf8'));
  assert.deepEqual(data,{id:'same-id',src:'https://my.neo.qili2.com/files/markcut/generated/a.wav',other:'https://other.example/files/demo/a.wav'});
  assert.equal(readFileSync(join(next,'generated','a.wav'),'utf8'),'unchanged media');
  assert.equal(readFileSync(join(backup,'exports','cache','a.json'),'utf8'),bytes);
  assert.equal(existsSync(join(next,'player','old.js')),false);
  assert.equal(JSON.parse(readFileSync(join(app,'file-mounts.json'),'utf8')).markcut,next);
 }finally{rmSync(app,{recursive:true,force:true});}
});
