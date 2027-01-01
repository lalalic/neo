import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { app, fake } from '../../_shared/test/harness.mjs';

test('the page reaches the recorder only through its service', async t => {
  const neo = await fake(({ path, body }) => path.endsWith('/status') ? { data: { state: 'idle' } } : path.endsWith('/command') ? { status: 422, data: { error: 'No recording plan is open' } }
    : body.id === 'e/a/0/video' ? { data: { path: '/tmp/\u6211\u7684 a.mp4' } } : { status: 404 });
  const plan = await app('recording-plan', { env: { NEO_APP_HOST_PORT: neo.port } });
  t.after(async () => { await plan.stop(); plan.remove(); neo.close(); });
  assert.equal((await plan.ask('GET', 'owner/api/status', undefined, 'wrong')).status, 401);
  assert.deepEqual((await plan.get('api/status')).body, { state: 'idle' });
  const call = neo.calls.at(-1);
  assert.equal(call.path, '/_neo/native/recording-plan/recording-plan/status'); assert.equal(call.headers.authorization, 'Bearer test-token');
  const refused = await plan.post('api/command', { command: 'select' });
  assert.deepEqual([refused.status, refused.body.error], [422, 'No recording plan is open']);
  assert.equal((await plan.get('media/e/a/0/video')).file, '/tmp/\u6211\u7684 a.mp4');
  assert.equal((await plan.get('media/x')).status, 404);
});

test('collects the plan files (.rp.json) in the Neo Projects folder', async t => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'neo-root-')));
  const write = (file, text) => { fs.mkdirSync(path.dirname(`${root}/${file}`), { recursive: true }); fs.writeFileSync(`${root}/${file}`, text); };
  write('market/runs/webhelm/demo.rp.json', JSON.stringify({ type: 'record-plan', version: 2, tour_id: 'webhelm-market', title: 'WebHelm 演示', language: 'zh', shots: [{ id: 'a' }, { id: 'b' }] }));
  write('market/broken.rp.json', '{ not json');
  write('market/plan.json', '{}');
  const neo = await fake(({ body }) => ({ data: { ok: true, status: { tour_id: 'webhelm-market', received: body } } }));
  const plan = await app('recording-plan', { env: { NEO_ROOT: root, NEO_APP_HOST_PORT: neo.port } });
  t.after(async () => { await plan.stop(); plan.remove(); neo.close(); fs.rmSync(root, { recursive: true, force: true }); });
  const { files } = (await plan.get('api/files')).body;
  assert.deepEqual(files.map(f => [f.path, f.check]).sort(), [['market/broken.rp.json', 'unreadable'], ['market/runs/webhelm/demo.rp.json', 'ok']]);
  assert.deepEqual(files.find(f => f.check === 'ok').summary, { title: 'WebHelm 演示', tour_id: 'webhelm-market', language: 'zh', shots: 2 });
  const one = (await plan.post('api/file', { path: 'market/runs/webhelm/demo.rp.json' })).body;
  assert.equal(one.data.shots.length, 2);
  assert.equal(one.text, undefined); assert.equal(one.absolute, undefined);
  assert.equal((await plan.post('api/file', { path: 'market/plan.json' })).status, 403);
  // Opening asks the recorder for the file where it is; a broken file never reaches it.
  const opened = (await plan.post('api/open', { path: 'market/runs/webhelm/demo.rp.json' })).body;
  assert.deepEqual(opened.status.received, { command: 'open_plan', args: { plan_path: `${root}/market/runs/webhelm/demo.rp.json` } });
  assert.equal(neo.calls.at(-1).path, '/_neo/native/recording-plan/recording-plan/command');
  assert.equal((await plan.post('api/open', { path: 'market/broken.rp.json' })).status, 422);
  assert.equal((await plan.post('api/open', { path: 'market/plan.json' })).status, 403);
  assert.equal(neo.calls.length, 1);
});
