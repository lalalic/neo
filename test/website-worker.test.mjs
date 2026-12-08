import test from 'node:test';
import assert from 'node:assert/strict';
import worker, {isWebsiteAsset,upstreamURL} from '../website-worker.mjs';
test('Neo homepage assets retain their existing routes',()=>{
  for (const route of ['/', '/setup/', '/setup/index.html', '/style.css', '/neo-local.svg', '/neo-work.svg', '/neo-work-mobile.svg', '/neo-mission.svg', '/neo-mission-mobile.svg'])
    assert.equal(isWebsiteAsset(route), true);
  for (const route of ['/mcp', '/mcp/rest/a', '/authorize', '/token', '/register',
      '/.well-known/oauth-protected-resource/mcp', '/dashboard/', '/relay/api/events', '/vnc'])
    assert.equal(isWebsiteAsset(route), false);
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
  const input = new Request('https://neo.qili2.com/mcp',{method:'POST',body:'{"method":"tools/list"}'});
  const result = await worker.fetch(input,{ASSETS:{fetch:()=>{throw Error('must not load static assets')}}});
  assert.equal(result.status,503);
});

test('setup selector never advertises unsupported Z.ai Neo MCP setup',async()=>{
  const fs=await import('node:fs/promises');
  const html=await fs.readFile(new URL('../website/setup/index.html',import.meta.url),'utf8');
  assert.match(html,/data-platform="chatgpt"/);
  assert.match(html,/data-platform="grok"/);
  assert.match(html,/data-platform="claude"/);
  assert.match(html,/data-platform="gemini"/);
  assert.doesNotMatch(html,/data-platform="z"/);
  assert.doesNotMatch(html,/>Z\\.ai</);
});
