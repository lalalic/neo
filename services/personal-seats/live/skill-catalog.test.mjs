import assert from 'node:assert/strict';
import test from 'node:test';
import {makeSkillCatalog,slashSkill} from './skill-catalog.mjs';

test('only a leading exact skill name is a candidate, not a path or pasted reference',()=>{
 assert.deepEqual(slashSkill('/demo-1 do this\nthen that'),{name:'demo-1',task:'do this\nthen that'});
 assert.deepEqual(slashSkill('/Demo'),{name:'demo',task:''});
 for(const invalid of ['/','/etc/passwd','look at /demo',' /demo','>/demo','https://host/demo','/demo;thing'])
  assert.equal(slashSkill(invalid),null,invalid);
});
test('only an existing unique installed path is expanded, failures are unchanged',async()=>{
 const hits=['/neo/fast/SKILL.md','/neo/slow/SKILL.md','/neo/two/SKILL.md'];
 let calls=0;
 const c=makeSkillCatalog({exists:p=>hits.includes(p),load:async()=>{
  calls++;return [
   {name:'fast',path:hits[0],description:'Review a demo. This later sentence is longer.'},{name:'fast',path:hits[0]},
   {name:'ambiguous',path:hits[1]},{name:'ambiguous',path:hits[2]},
   {name:'missing',path:'/not/found/SKILL.md'},{name:'broken',path:'/private/other.txt'},
   {name:'inject',path:'/neo/(fake)/SKILL.md'}
  ];
 }});
 assert.deepEqual(await c.list(),['fast']);
 assert.deepEqual(await c.catalog(),[{name:'fast',description:'Review a demo.'}]);
 assert.equal(await c.expand('/fast  something'),`【user require use skill (${hits[0]})】\nsomething`);
 for(const text of ['/ambiguous hello','/missing','/broken','/unknown','/inject'])assert.equal(await c.expand(text),null);
 assert.equal(calls,1);
 hits.shift();assert.equal(await c.expand('/fast'),null);
 const offline=makeSkillCatalog({load:()=>{throw Error('offline');}});
 assert.deepEqual(await offline.list(),[]);assert.equal(await offline.expand('/fast'),null);
});
