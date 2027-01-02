import test from 'node:test';
import assert from 'node:assert/strict';
import { insertShot } from '../web/owner/shot-insert.mjs';

function fixture() {
  const old = [{ id: 'a', takes: [{ take: 1 }] }, { id: 'b', decision: { status: 'kept' } }];
  const plan = { tour_id: 'test', state: 'ready', shots: old, recording: { phase: 'idle' } };
  const calls = [];
  let shots = [...old];
  const command = async (name, args) => {
    calls.push(name);
    if (name === 'add_shot') shots.splice(args.shot_id ? shots.findIndex(s => s.id === args.shot_id) + 1 : shots.length, 0, { id: 'new' });
    if (name === 'update_shot') shots = shots.map(s => s.id === args.shot_id ? { ...s, ...args } : s);
    if (name === 'move_shot') shots.splice(args.to, 0, shots.splice(shots.findIndex(s => s.id === args.shot_id), 1)[0]);
    return { shot_id: 'new', status: { ...plan, shots } };
  };
  return { plan, old, calls, command, shots: () => shots };
}
for (const index of [0, 1, 2]) test('insert at ' + index + ' preserves original shots and takes', async () => {
  const f = fixture();
  assert.equal(await insertShot(f.command, f.plan, { index, title: 'Overview', kind: 'camera', script: ['Hello'], actions: [], target_duration_s: 60 }), 'new');
  assert.equal(f.shots()[index].kind, 'camera');
  assert.deepEqual(f.shots().filter(s => s.id !== 'new'), f.old);
  assert.deepEqual(f.calls, index === 0 ? ['add_shot', 'update_shot', 'move_shot'] : ['add_shot', 'update_shot']);
});
test('invalid input and active recording make no writes', async () => {
  const f = fixture();
  await assert.rejects(insertShot(f.command, f.plan, { index: 5 }), /index/);
  await assert.rejects(insertShot(f.command, f.plan, { kind: 'bad' }), /kind/);
  await assert.rejects(insertShot(f.command, { ...f.plan, recording: { phase: 'recording' } }), /progress/);
  assert.deepEqual(f.calls, []);
});
test('unverified creation stops before modifying or moving', async () => {
  const f = fixture();
  await assert.rejects(insertShot(async () => ({ shot_id: 'a', status: f.plan }), f.plan), /inspect plan/i);
});
