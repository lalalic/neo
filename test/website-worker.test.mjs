import test from 'node:test';
import assert from 'node:assert/strict';
import worker, {createWebsiteWorker, isWebsiteAsset, latestMacDownloadURL} from '../website-worker.mjs';
test('Neo homepage assets retain their existing routes',()=>{
  for (const route of ['/', '/setup/', '/setup/index.html', '/style.css', '/neo-local.svg', '/neo-work.svg', '/neo-work-mobile.svg', '/neo-mission.svg', '/neo-mission-mobile.svg', '/files/deepseek/bootstrap.md'])
    assert.equal(isWebsiteAsset(route), true);
  for (const route of ['/mcp', '/mcp/rest/a', '/authorize', '/token', '/register',
      '/.well-known/oauth-protected-resource/mcp', '/dashboard/', '/relay/api/events', '/vnc'])
    assert.equal(isWebsiteAsset(route), false);
});
test('homepage is not a private MCP/OAuth/Relay gateway',async()=>{
 const sites={ASSETS:{fetch:async()=>new Response('website')}};
 for(const path of ['/mcp','/mcp/rest/token','/authorize','/token','/xchat/bootstrap','/dashboard/','/relay/api/jobs','/orchestrator-chat/health','/agent','/files/private.txt','/files/z-chat/bootstrap.md']){
  const response=await worker.fetch(new Request('https://neo.qili2.com'+path),sites);
  assert.equal(response.status,404,path+' must not reach personal gateway');
 }
});
test('only public neo hostname can be handled by homepage Worker',async()=>{
 const env={ASSETS:{fetch:async()=>new Response('website')}};
 for(const url of ['https://my.neo.qili2.com/mcp',
   'https://my.neo.qili2.com/authorize',
   'https://my.neo.qili2.com/',
   'http://neo.qili2.com/',
   'https://evil.example/mcp']){
  const response=await worker.fetch(new Request(url),env);
  assert.equal(response.status,404,url);
 }
});
test('homepage cannot proxy personal requests even with legacy origin env injected',async()=>{
 const env={NEO_TUNNEL_ORIGIN:'https://neo-origin.qili2.com',
  ASSETS:{fetch:async()=>{throw Error('not a public path')}}};
 const response=await worker.fetch(new Request('https://my.neo.qili2.com/mcp'),env);
 assert.equal(response.status,404);
});
test('homepage is served by bound static assets, not tunnel',async()=>{
  const input = new Request('https://neo.qili2.com/setup/');
  const result = await worker.fetch(input,{ASSETS:{fetch:async()=>new Response('selector')}});
  assert.equal(await result.text(),'selector');
  const spoof = await worker.fetch(new Request('https://evil.example/mcp'),{});
  assert.equal(spoof.status,404);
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
 for(const provider of ['deepseek']){
  const canonical=await readFile(new URL('../docs/'+provider+'/bootstrap.md',import.meta.url),'utf8');
  const published=await readFile(new URL('../website/files/'+provider+'/bootstrap.md',import.meta.url),'utf8');
  assert.equal(published,canonical);
  assert.match(published,/my\.neo\.qili2\.com\/mcp/);
 }
 await assert.rejects(readFile(new URL('../website/files/z-chat/bootstrap.md',import.meta.url),'utf8'),{code:'ENOENT'});
 assert.equal(isWebsiteAsset('/files/z-chat/bootstrap.md'),false);
 assert.equal(isWebsiteAsset('/files/secret.txt'),false);
});

const releaseFixture = {
 tag_name: 'neo-v2.3.31', draft: false, prerelease: false,
 assets: [{name: 'Neo-2.3.31-macos.dmg', state: 'uploaded',
   browser_download_url: 'https://github.com/lalalic/neox/releases/download/neo-v2.3.31/Neo-2.3.31-macos.dmg'}]
};

test('homepage download link resolves via Worker rather than release listing', async()=>{
 const {readFile} = await import('node:fs/promises');
 const html=await readFile(new URL('../website/index.html',import.meta.url),'utf8');
 assert.match(html, /class="cta" href="\/download\/mac"/);
 assert.equal(isWebsiteAsset('/download/mac'), false);
});

test('only an exact published versioned macOS DMG is eligible',()=>{
 const url = latestMacDownloadURL(releaseFixture);
 assert.equal(url, releaseFixture.assets[0].browser_download_url);
 for (const alteration of [
   {draft:true}, {prerelease:true}, {tag_name:'neo-v2.3.31-beta'},
   {tag_name:'neo-v../../bad'}, {assets:[]},
   {assets:[{...releaseFixture.assets[0], state:'new'}]},
   {assets:[{...releaseFixture.assets[0], browser_download_url:'https://evil.example/dmg'}]}
 ]) assert.equal(latestMacDownloadURL({...releaseFixture,...alteration}), null);
});

test('GET/HEAD download redirect to the published DMG, not a build action',async()=>{
 let calls=0;
 const website=createWebsiteWorker(async(url, opts)=>{
   calls++;
   assert.equal(url,'https://api.github.com/repos/lalalic/neox/releases/latest');
   assert.equal(opts.cf.cacheTtlByStatus['200-299'],300);
   return Response.json(releaseFixture);
 });
 for (const method of ['GET','HEAD']) {
   const result=await website.fetch(new Request('https://neo.qili2.com/download/mac',{method}),{});
   assert.equal(result.status,302);
   assert.equal(result.headers.get('Location'),releaseFixture.assets[0].browser_download_url);
 }
 assert.equal(calls,2);
 assert.equal((await website.fetch(new Request('https://neo.qili2.com/download/mac',{method:'POST'}),{})).status,405);
 assert.equal(calls,2);
});

test('download lookup failure never proxies or redirects to arbitrary origin',async()=>{
 for(const unavailable of [async()=>{throw Error('offline')},
   async()=>new Response('rate limited',{status:403}),
   async()=>Response.json({...releaseFixture, draft:true})]){
   const website=createWebsiteWorker(unavailable);
   const response=await website.fetch(new Request('https://neo.qili2.com/download/mac'),{});
   assert.equal(response.status,503);
   assert.equal(response.headers.get('Location'),null);
   assert.equal(response.headers.get('Cache-Control'),'no-store');
 }
 const website=createWebsiteWorker(async()=>Response.json(releaseFixture));
 assert.equal((await website.fetch(new Request('https://my.neo.qili2.com/download/mac'),{})).status,404);
});
