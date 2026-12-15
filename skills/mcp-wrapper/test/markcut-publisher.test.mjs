import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {markcutPublisher} from '../markcut-publisher.mjs';

test('host owns publish configuration and scoped legacy URL mappings',()=>{
 const app=mkdtempSync(join(tmpdir(),'markcut-host-'));
 try{
  writeFileSync(join(app,'deployment.json'),JSON.stringify({tunnelMode:'named',publicHostname:'my.neo.qili2.com'}));
  writeFileSync(join(app,'file-mounts.json'),JSON.stringify({demo:'/tmp/demo'}));
  const config=markcutPublisher(app),rules=config.rewrites;
  assert.equal(config.exportRoot,join(app,'exports','markcut'));
  assert.equal(config.origin,'https://my.neo.qili2.com');
  assert.equal(rules['https://neoy.qili2.com/files/demo/'],'https://my.neo.qili2.com/files/demo/');
  assert.equal(rules['https://my.neo.qili2.com/preview-files/_neoy/markcut/'],'https://my.neo.qili2.com/preview-files/markcut/');
  assert.equal(rules['https://neoy.qili2.com/files/unrelated/'],undefined);
  writeFileSync(join(app,'deployment.json'),JSON.stringify({tunnelMode:'named',publicHostname:'other.example.test'}));
  assert.equal(markcutPublisher(app).rewrites['https://neoy.qili2.com/files/demo/'],undefined);
 }finally{rmSync(app,{recursive:true,force:true});}
});
