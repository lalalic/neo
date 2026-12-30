import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { recover, uploadPrivate } from '../server/browser.mjs';
import { openDB } from '../server/db.mjs';
import { createServer } from '../server/http.mjs';

const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10, 1, 2, 3, 4]), CHANNEL = 'UC' + 'a'.repeat(22), UP = 'b'.repeat(32);
async function make(t, reply = {}) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'doodle-')), calls = [], db = openDB(dir);
  const server = createServer(db, { id: 'doodle-order', token: 'secret' }, async (action, config) => { calls.push([action, config]); return typeof reply === 'function' ? reply() : reply; });
  await new Promise(r => server.listen(0, '127.0.0.1', r));
  t.after(() => { server.close(); fs.rmSync(dir, { recursive: true, force: true }); });
  const send = (method, url, body, headers = {}) => fetch(`http://127.0.0.1:${server.address().port}${url}`, { method, body, headers: { authorization: 'Bearer secret', ...headers } });
  const as = who => async (command, args = {}) => { const r = await send('POST', `/${who}/api/command`, JSON.stringify({ command, args })); return { code: r.status, ...(await r.json()) }; };
  const owner = as('owner'), kid = as('guest');
  await owner('create_series', { title: 'S', episodes: [1, 2, 3].map(n => ({ title: `E${n}`, owner_note: 'SECRET-NOTE', items: ['a', 'b'] })) });
  const ids = db.state.episodes.map(e => e.id);
  const piece = (order, offset, total, data, type = 'image/png', upload = UP) => send('POST', '/guest/api/upload', data, { 'x-app-order': order, 'x-app-upload': upload, 'x-app-type': type, 'x-app-offset': String(offset), 'x-app-total': String(total) });
  const handIn = async (id, value) => { await owner('send_order', { episode_id: id }); assert.equal((await piece(id, 0, 12, PNG)).status, 200); await kid('set_may_publish', { order_id: id, value }); assert.equal((await kid('hand_in', { order_id: id })).code, 200); assert.equal((await owner('accept_art', { episode_id: id })).code, 200); };
  const video = async id => { const file = path.join(dir, 'in.mp4'), video_id = db.state.episodes.find(e => e.id === id).videos[1].id; fs.writeFileSync(file, 'v'); assert.equal((await owner('set_video', { episode_id: id, video_id, path: file })).code, 200); return { episode_id: id, video_id }; };
  return { dir, db, calls, send, owner, kid, ids, piece, handIn, video };
}
const settled = async db => { while (db.state.job?.running) await new Promise(r => setTimeout(r, 5)); };

test('only Neo.app gets in, and the two sides stay apart', async t => {
  const { send, owner, kid, ids } = await make(t);
  assert.equal((await send('GET', '/health', undefined, { authorization: 'Bearer nope' })).status, 401);
  assert.equal((await send('GET', '/other/api/status')).status, 404);
  await owner('send_order', { episode_id: ids[0] });
  const view = await (await send('GET', '/guest/api/status')).text();
  assert.match(view, /E1/); assert.doesNotMatch(view, /E2|SECRET-NOTE|videos/);
  for (const c of ['send_order', 'accept_art', 'upload_private', 'constructor']) assert.equal((await kid(c, { episode_id: ids[1] })).code, 422);
  assert.equal((await kid('set_item', { order_id: ids[1], item_id: 'x' })).code, 422);
});

test('nothing uploads without her yes, approval and confirmation', async t => {
  const { owner, kid, ids, handIn, video, calls, db } = await make(t);
  await owner('set_channel', { channel_id: CHANNEL }); await handIn(ids[0], false);
  const v = await video(ids[0]), confirm = { ...v, confirm: true };
  assert.equal((await owner('approve_video', v)).code, 422);
  await kid('set_may_publish', { order_id: ids[0], value: true });
  assert.equal((await owner('upload_private', confirm)).code, 422);
  assert.equal((await owner('approve_video', v)).code, 200);
  assert.equal((await owner('upload_private', v)).code, 422);
  await kid('set_may_publish', { order_id: ids[0], value: false });
  assert.equal(db.state.episodes[0].videos[1].status, 'review');
  assert.equal((await owner('upload_private', confirm)).code, 422);
  assert.equal(calls.length, 0);
});

test('an upload is private, labelled, and an uncertain one is never repeated', async t => {
  const { owner, ids, handIn, video, calls, db } = await make(t, { status: 'submitted_unverified' });
  await owner('set_channel', { channel_id: CHANNEL }); await handIn(ids[0], true);
  const v = await video(ids[0]); await owner('approve_video', v);
  assert.equal((await owner('upload_private', { ...v, confirm: true })).code, 200); await settled(db);
  assert.equal(calls.length, 1); assert.equal(calls[0][1].visibility, 'PRIVATE'); assert.match(calls[0][1].desc, /made with AI/); assert.equal(calls[0][1].expected_account, CHANNEL);
  assert.equal(db.state.episodes[0].videos[1].status, 'unverified');
  assert.equal((await owner('upload_private', { ...v, confirm: true })).code, 422);
  assert.equal((await owner('resolve_upload', { ...v, post_url: 'https://evil.example/youtube.com/' })).code, 422);
  assert.equal((await owner('resolve_upload', { ...v, post_url: 'https://www.youtube.com/shorts/x' })).code, 200);
  assert.equal(calls.length, 1);
});

test('a job cut off by a restart becomes unknown, not repeated', async t => {
  const { owner, ids, handIn, video, db, dir } = await make(t);
  await owner('set_channel', { channel_id: CHANNEL }); await handIn(ids[0], true);
  const v = await video(ids[0]); await owner('approve_video', v);
  uploadPrivate(db, v.episode_id, v.video_id, true, () => new Promise(() => {}));
  const again = openDB(dir); recover(again);
  assert.equal(again.state.job.running, false); assert.equal(again.state.episodes[0].videos[1].status, 'unverified');
});

test('files: order, type, size and place are checked', async t => {
  const { send, owner, kid, ids, piece, db, dir } = await make(t);
  for (const id of ids.slice(0, 2)) await owner('send_order', { episode_id: id });
  assert.equal((await owner('send_order', { episode_id: ids[2] })).code, 422);
  for (const [i, off, total, data, type, up] of [[2, 0, 12, PNG], [0, 0, 4, Buffer.from('<htm')], [0, 0, 12, PNG, 'text/html'], [0, 0, 12, PNG, 'image/png', '../x'], [0, 0, 5, PNG], [0, 12, 14, Buffer.from([9, 9])]]) assert.equal((await piece(ids[i], off, total, data, type, up)).status, 422);
  assert.equal((await piece(ids[0], 0, 14, PNG)).status, 200);
  assert.equal((await piece(ids[0], 5, 14, Buffer.from([9]))).status, 422);
  const { status } = await (await piece(ids[0], 12, 14, Buffer.from([9, 9]))).json(), art = status.orders[0].art[0];
  const file = (await send('GET', `/guest/${art.url}`)).headers.get('x-neo-file');
  assert.deepEqual(fs.readFileSync(path.join(dir, file)), Buffer.concat([PNG, Buffer.from([9, 9])]));
  assert.equal((await send('GET', `/guest/media/${ids[0]}/state.json`)).status, 404);
  assert.equal((await send('GET', `/guest/media/${ids[0]}/${db.state.episodes[0].videos[0].id}`)).status, 404);
  assert.equal((await kid('hand_in', { order_id: ids[0] })).code, 422);
  await kid('set_may_publish', { order_id: ids[0], value: false }); assert.equal((await kid('hand_in', { order_id: ids[0] })).code, 200);
  assert.equal((await kid('remove_art', { order_id: ids[0], art_id: art.id })).code, 422);
  assert.equal((await owner('ask_change', { episode_id: ids[0], note: 'x' })).code, 200); await kid('hand_in', { order_id: ids[0] });
  assert.equal((await owner('ask_change', { episode_id: ids[0], note: 'y' })).code, 422);
});

test('unreadable data is kept and never overwritten', async t => {
  const { dir } = await make(t), file = path.join(dir, 'state.json');
  fs.writeFileSync(file, 'broken'); const db = openDB(dir);
  assert.ok(db.problem); assert.throws(() => db.commit(() => {})); assert.equal(fs.readFileSync(file, 'utf8'), 'broken');
});
