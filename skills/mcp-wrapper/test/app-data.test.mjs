import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,mkdirSync,writeFileSync,rmSync,existsSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {neoAppData} from '../app-data.mjs';
import {operationsDirectory,deliveryDirectory,reviewNotifyURL} from '../markcut.mjs';
import {defaultDirectory} from '../review-delivery.mjs';

test('wrapper uses canonical app storage with no legacy directory',()=>{
 const home=mkdtempSync(join(tmpdir(),'neo-app-data-'));
 const old=process.env.NEO_HOME;
 try{
  process.env.NEO_HOME=home;
  mkdirSync(join(home,'data','app'),{recursive:true});
  writeFileSync(join(home,'layout-v1'),'1\n');
  writeFileSync(join(home,'data','app','deployment.json'),JSON.stringify({mcpPort:18888}));
  assert.equal(neoAppData(),join(home,'data','app'));
  assert.equal(operationsDirectory(),join(home,'data','app','exports','_neoy','markcut','operations'));
  assert.equal(deliveryDirectory(),join(home,'data','app','apns','preview-requests'));
  assert.equal(defaultDirectory(),deliveryDirectory());
  assert.equal(reviewNotifyURL({override:null}),'http://127.0.0.1:18888/mobile/notify');
  assert.equal(neoAppData({},home),join(home,'.neo','data','app'));
  assert.equal(existsSync(join(home,'Library')),false);
  assert.throws(()=>neoAppData({NEO_HOME:'relative'}),/absolute/);
  writeFileSync(join(home,'layout-v1'),'bad');
  assert.throws(()=>neoAppData(),/marker/);
  rmSync(join(home,'layout-v1'));
  mkdirSync(join(home,'state'));
  writeFileSync(join(home,'state','layout-migration.json'),'{}');
  assert.throws(()=>neoAppData(),/pending/);
 }finally{
  if(old===undefined)delete process.env.NEO_HOME;else process.env.NEO_HOME=old;
  rmSync(home,{recursive:true,force:true});
 }
});
