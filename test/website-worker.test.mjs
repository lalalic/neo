import test from 'node:test';
import assert from 'node:assert/strict';
import worker, {isWebsiteAsset,upstreamURL} from '../website-worker.mjs';
test('Neo homepage assets retain their existing routes',()=>{
  for (const route of ['/', '/setup/', '/setup/index.html', '/style.css', '/neo-local.svg', '/neo-work.svg', '/neo-work-mobile.svg', '/neo-mission.svg', '/neo-mission-mobile.svg', '/files/z-chat/bootstrap.md', '/files/deepseek/bootstrap.md'])
    assert.equal(isWebsiteAsset(route), true);
  for (const route of ['/mcp', '/mcp/rest/a', '/authorize', '/token', '/register',
      '/.well-known/oauth-protected-resource/mcp', '/dashboard/', '/relay/api/events', '/vnc'])
    assert.equal(isWebsiteAsset(route), false);
});
test('homepage is not a private MCP/OAuth/Relay gateway',async()=>{
 const sites={ASSETS:{fetch:async()=>new Response('website')}};
 for(const path of ['/mcp','/mcp/rest/token','/authorize','/token','/xchat/bootstrap','/dashboard/','/relay/api/jobs','/orchestrator-chat/health','/agent','/files/private.txt']){
  const response=await worker.fetch(new Request('https://neo.qili2.com'+path),sites);
  assert.equal(response.status,404,path+' must not reach personal gateway');
 }
 const privateWithoutOrigin=await worker.fetch(new Request('https://my.neo.qili2.com/mcp'),sites);
 assert.equal(privateWithoutOrigin.status,503,'private host requires configured tunnel origin');

});
test('tunnel route preserves path and query, rejects malformed origins',()=>{
  assert.equal(
    upstreamURL('https://neo.qili2.com/mcp?session=1','https://neo-origin.qili2.com').href,
    'https://neo-origin.qili2.com/mcp?session=1');
  for (const origin of ['http://neo-origin.qili2.com','https://evil.com/a','https://user:pass@evil.com','https://evil.com?x=1'])
    assert.throws(()=>upstreamURL('https://neo.qili2.com/mcp',origin));
});
test('homepage is served by bound static assets, not tunnel',async()=>{
  const input = new Request('https://neo.qili2.com/setup/');
  const result = await worker.fetch(input,{ASSETS:{fetch:async()=>new Response('selector')}});
  assert.equal(await result.text(),'selector');
  const spoof = await worker.fetch(new Request('https://evil.example/mcp'),{});
  assert.equal(spoof.status,404);
});
test('tunnel cannot fall back to static assets when origin is unavailable', async()=>{
  const input = new Request('https://my.neo.qili2.com/mcp',{method:'POST',body:'{"method":"tools/list"}'});
  const result = await worker.fetch(input,{ASSETS:{fetch:()=>{throw Error('must not load static assets')}}});
  assert.equal(result.status,503);
});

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
test('dynamic setup JS is served as a public website asset, never through MCP tunnel',()=>{
  assert.equal(isWebsiteAsset('/setup/setup.js'),true);
  assert.equal(isWebsiteAsset('/setup/?platform=chatgpt'),false);
});

test('public bootstrap files are generated from canonical docs and never expose other /files paths',async()=>{
 const {readFile}=await import('node:fs/promises');
 for(const provider of ['z-chat','deepseek']){
  const canonical=await readFile(new URL('../docs/'+provider+'/bootstrap.md',import.meta.url),'utf8');
  const published=await readFile(new URL('../website/files/'+provider+'/bootstrap.md',import.meta.url),'utf8');
  assert.equal(published,canonical);
  assert.match(published,/my\.neo\.qili2\.com\/mcp/);
 }
 assert.equal(isWebsiteAsset('/files/secret.txt'),false);
});
