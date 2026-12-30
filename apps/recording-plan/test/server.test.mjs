import assert from 'node:assert/strict';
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
