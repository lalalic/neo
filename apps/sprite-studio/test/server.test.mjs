import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import fs from 'node:fs';
import test from 'node:test';
import { app, bridge, fake, PNG, privateFile } from '../../_shared/test/harness.mjs';

const sha = data => createHash('sha256').update(data).digest('hex');
const responseId = `resp_dots_${'a'.repeat(48)}`, artifactId = `spv_${'b'.repeat(48)}`, sha256 = sha(PNG), jobId = 'c'.repeat(48);
const glb = Buffer.from('glTF-model'), chosen = { responseId, artifactId, sha256 }, job = { jobId, sha256 };

test('photo, approved concept, 3D model, desktop', async t => {
  let approved = false, cancelled = false, prepared = 200, applied = null;
  const neos = await fake(({ path, body }) => {
    if (path.endsWith('/responses')) return { data: body.action === 'create' ? { id: responseId, status: 'in_progress' } : { id: body.id, status: 'completed' } };
    if (body.action === 'prepare') return { status: prepared, data: { key: `studio_${'e'.repeat(48)}`, input: 'draw' } };
    if (body.action === 'approve') { approved = true; return { data: { status: 'owner-approved-2d', artifactId, sha256 } }; }
    return { data: { id: responseId, status: 'completed', approved, artifactId, sha256, previewPNG: PNG.toString('base64') } };
  });
  const worker = await fake(({ path }) => path.endsWith('/mesh') ? { type: 'model/gltf-binary', data: glb } : path.endsWith('/start') ? { status: 202, data: { id: jobId, sha256 } }
    : { data: cancelled ? { status: 'cancelled' } : { status: 'ready', model: 'Hyper3D Rodin Gen-2.5', format: 'glb', ...chosen, meshSHA256: sha(glb), vertices: 4, triangles: 4 } });
  const neo = await fake(({ path, body }) => {
    if (path.endsWith('/fulfilled')) return { data: { done: Boolean(applied), state: applied } };
    if (path.endsWith('/apply')) applied = { revision: 1, activeSHA256: body.sha256 };
    return { data: applied ?? { revision: 0 } };
  });
  const studio = await app('sprite-studio', { env: { NEO_NEOS_PORT: neos.port, NEO_APP_HOST_PORT: neo.port } });
  t.after(async () => { await studio.stop(); studio.remove(); for (const s of [neos, worker, neo]) s.close(); });
  bridge(studio.home); privateFile(`${studio.home}/.neo/data/app/sprite-studio-gnm/endpoint.json`, JSON.stringify({ version: 1, port: worker.port, key: 'f'.repeat(64) }));

  const photo = { pngBase64: PNG.toString('base64'), style: 'comic', customStyle: '', requestKey: randomUUID() };
  assert.equal((await studio.post('api/concepts/generate', { ...photo, style: 'constructor' })).status, 422);
  assert.equal((await studio.post('api/concepts/generate', { ...photo, extra: 1 })).status, 422);
  prepared = 202; assert.equal((await studio.post('api/concepts/generate', photo)).status, 503, 'an unexpected answer starts no job');
  prepared = 200; assert.equal((await studio.post('api/concepts/generate', photo)).body.id, responseId);
  assert.equal(neos.calls.filter(c => c.body.action === 'create').length, 1);
  assert.equal((await studio.post('api/concepts/status', { responseId })).body.previewPNG, photo.pngBase64);

  assert.equal((await studio.post('api/gnm/start', chosen)).status, 409, 'not approved yet'); assert.equal(worker.calls.length, 0);
  await studio.post('api/concepts/approve', chosen);
  assert.equal((await studio.post('api/gnm/start', chosen)).body.id, jobId);
  assert.deepEqual([worker.calls[0].headers['x-neo-approved-png'], worker.calls[0].body.equals(PNG)], [sha256, true]);
  const mesh = await studio.post('api/gnm/mesh', job); assert.ok(fs.readFileSync(mesh.file).equals(glb)); assert.ok(mesh.file.startsWith(studio.files));

  const apply = { expectedRevision: 0, requestId: randomUUID(), ...chosen, jobId, meshSHA256: sha(glb) };
  assert.equal((await studio.post('api/appearance/apply', { ...apply, meshSHA256: 'a'.repeat(64) })).status, 409);
  cancelled = true; assert.equal((await studio.post('api/appearance/apply', apply)).status, 409); assert.equal(applied, null);
  cancelled = false; assert.equal((await studio.post('api/appearance/apply', apply)).body.revision, 1);
  assert.deepEqual(Object.keys(neo.calls.at(-1).body).sort(), ['commitment', 'expectedRevision', 'file', 'requestId', 'sha256', 'triangles', 'vertices']);
  const before = worker.calls.length; assert.equal((await studio.post('api/appearance/apply', apply)).body.revision, 1); assert.equal(worker.calls.length, before, 'a repeated click changes nothing');
});
