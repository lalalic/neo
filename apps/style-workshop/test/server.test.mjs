import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import test from 'node:test';
import { app, bridge, fake, PNG, privateFile } from '../../_shared/test/harness.mjs';

const sha = data => createHash('sha256').update(data).digest('hex'), key = '0f8b7c1e-1111-4222-8333-123456789abc';
const webp = Buffer.concat([Buffer.from('RIFF0000WEBP'), Buffer.from('picture')]);
function atlas(folder) {
  const ids = [...Array(13).keys()].map(n => 101 + n).concat([...Array(19).keys()].map(n => 201 + n));
  const styles = ids.map((n, i) => ({ id: i + 1, sourceID: String(n), name: 'n', group: 'g', recipe: 'r', scenes: i ? ['s'] : ['s', 's'], images: (i ? [1] : [1, 2]).map(j => ({ name: `${i + 1}-${j}.webp`, sha256: sha(webp) })) }));
  privateFile(`${folder}/catalog.json`, JSON.stringify({ source: 'https://github.com/lhlGitHub/frame-atlas', revision: 'fbaf6a9cb6c64d39ffa0eb869817445d5b25f379', styles }));
  privateFile(`${folder}/1-1.webp`, webp);
}
test('draws with checked input and hands out only checked pictures', async t => {
  let answer = { status: 202, data: { key, status: 'submitted' } };
  const neos = await fake(() => answer), app1 = await app('style-workshop', { env: { NEO_NEOS_PORT: neos.port } });
  t.after(async () => { await app1.stop(); app1.remove(); neos.close(); });
  const good = { key, style: 1, prompt: '\u4e00\u53ea\u732b', png: PNG.toString('base64') };
  assert.equal((await app1.get('api/catalog')).status, 503);
  const folder = `${app1.home}/.neo/data/app/style-workshop-atlas`; atlas(folder);
  assert.equal((await app1.get('api/catalog')).body.styles.length, 32);
  assert.equal((await app1.get('media/1-1.webp')).file, `${folder}/1-1.webp`);
  assert.equal((await app1.get('media/catalog.json')).status, 404);
  assert.equal((await app1.post('api/generate', good)).status, 503, 'no key, nothing sent'); assert.equal(neos.calls.length, 0);
  bridge(app1.home);
  for (const bad of [{ ...good, style: 33 }, { ...good, prompt: ' ' }, { ...good, key: 'x' }, { ...good, extra: 1 }, { ...good, png: PNG.subarray(0, 40).toString('base64') }, { ...good, png: Buffer.concat([PNG, Buffer.from('more')]).toString('base64') }])
    assert.equal((await app1.post('api/generate', bad)).status, 422);
  assert.equal(neos.calls.length, 0);
  assert.deepEqual((await app1.post('api/generate', good)).body, { key, status: 'submitted' });
  assert.deepEqual([neos.calls[0].path, neos.calls[0].headers.host, neos.calls[0].body.action], ['/dots/_machine/style-workshop', 'my.neo.qili2.com', 'generate']);
  answer = { data: { key, status: 'completed', sha256: sha(PNG), png: PNG.toString('base64') } };
  assert.equal((await app1.post('api/result', { key })).status, 200);
  answer.data.sha256 = 'a'.repeat(64); assert.equal((await app1.post('api/result', { key })).status, 422);
  answer = { status: 429 }; assert.equal((await app1.post('api/status', { key })).status, 429);
  fs.chmodSync(folder, 0o755); assert.equal((await app1.get('api/catalog')).status, 503);
});
