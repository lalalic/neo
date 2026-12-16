import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile,readdir} from 'node:fs/promises';
test('setup selector is populated only by Neo.app and has no static platform guesses',async()=>{
  const fs=await import('node:fs/promises');
  const html=await fs.readFile(new URL('../website/setup/index.html',import.meta.url),'utf8');
  const script=await fs.readFile(new URL('../website/setup/setup.js',import.meta.url),'utf8');
  assert.doesNotMatch(html,/data-platform=/);
  assert.doesNotMatch(html,/data-platform="z"/);
  assert.match(html,/id="platforms"/);
  assert.match(html,/Loading platforms from Neo\.app/);
  assert.match(html,/Opened this page directly\?/);
  assert.match(html,/Connect Neo to/);
  assert.match(html,/setup\/setup\.js/);
  assert.match(script,/neo:setup-catalog/);
  assert.match(script,/neo\.setup\.catalog\.v1/);
  assert.match(script,/item\.connected/);
});
test('public bootstrap files are generated from canonical docs and never expose other /files paths',async()=>{
 const {readFile}=await import('node:fs/promises');
 for(const provider of ['deepseek']){
  const canonical=await readFile(new URL('../docs/'+provider+'/bootstrap.md',import.meta.url),'utf8');
  const published=await readFile(new URL('../website/files/'+provider+'/bootstrap.md',import.meta.url),'utf8');
  assert.equal(published,canonical);
  assert.match(published,/my\.neo\.qili2\.com\/mcp/);
 }
 await assert.rejects(readFile(new URL('../website/files/z-chat/bootstrap.md',import.meta.url),'utf8'),{code:'ENOENT'});
});

test('static site uses GitHub releases and contains no server entrypoints',async()=>{
 const html=await readFile(new URL('../website/index.html',import.meta.url),'utf8');
 assert.match(html,/href="https:\/\/github.com\/lalalic\/neox\/releases\/latest"/);
 const files=await readdir(new URL('../website/',import.meta.url));
 for(const name of ['worker.mjs','wrangler.json','functions','_worker.js']) assert.ok(!files.includes(name));
 assert.equal((await readFile(new URL('../website/CNAME',import.meta.url),'utf8')).trim(),'neo.qili2.com');
});
