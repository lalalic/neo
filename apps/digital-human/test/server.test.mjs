import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import fs from 'node:fs';
import test from 'node:test';
import { app, fake, privateFile } from '../../_shared/test/harness.mjs';

const sleep = ms => new Promise(done => setTimeout(done, ms));
const bash = (file, text) => { fs.mkdirSync(file.slice(0, file.lastIndexOf('/')), { recursive: true }); fs.writeFileSync(file, `#!/bin/sh\n${text}\n`, { mode: 0o755 }); };
async function lab(t, options = {}) {
  const human = await app('digital-human', options), folder = `${human.home}/.neo/data/app/digital-human`;
  t.after(async () => { await human.stop(); human.remove(); });
  const make = (name, ...args) => { execFileSync('ffmpeg', ['-v', 'error', '-y', ...args, `${human.home}/${name}`]); return `${human.home}/${name}`; };
  human.media = { video: make('\u81ea\u62cd me.mp4', '-f', 'lavfi', '-i', 'testsrc=s=128x224:r=25', '-t', '1.5', '-pix_fmt', 'yuv420p'), voice: make('me.wav', '-f', 'lavfi', '-i', 'sine=440', '-t', '2'),
    result: make('result.mp4', '-f', 'lavfi', '-i', 'testsrc=s=128x224:r=25', '-f', 'lavfi', '-i', 'sine=440', '-t', '2', '-pix_fmt', 'yuv420p', '-c:a', 'aac') };
  human.folder = folder; human.record = () => JSON.parse(fs.readFileSync(`${folder}/lab.json`));
  human.act = async (command, args) => { const r = await human.post('api/command', { command, args }); return r.status === 200 ? r.body : Object.assign(r.body, { status: r.status }); };
  human.sources = async () => ({ video: (await human.act('add_source', { path: human.media.video, label: '\u81ea\u62cd' })).source, voice: (await human.act('add_source', { path: human.media.voice })).source });
  human.until = async (id, ok) => { for (let i = 0; i < 80; i++) { const run = (await human.get('api/status')).body.runs.find(r => r.id === id); if (ok(run)) return run; await sleep(250); } throw Error(`timeout: ${JSON.stringify((await human.get('api/status')).body.runs)}`); };
  return human;
}
const ended = run => !['running', 'stopping'].includes(run.status);

test('sources, imports, ratings and the best picks', async t => {
  const h = await lab(t), { video } = await h.sources();
  assert.equal((await h.act('add_source', { path: h.media.video })).source, video, 'the same file is one source');
  for (const args of [{ path: 'me.mp4' }, { path: '/etc/hosts' }, { path: `${h.home}/none.wav` }, { path: h.media.voice, kind: 'video' }]) assert.equal((await h.act('add_source', args)).status, 422);
  fs.writeFileSync(`${h.home}/bad.glb`, 'glTF nothing at all to see here'); assert.equal((await h.act('add_source', { path: `${h.home}/bad.glb` })).status, 422);
  assert.equal((await h.get(`media/s/${video}`)).file, fs.realpathSync(h.media.video));
  for (const id of ['s/none', 's/../x', `s/${video}/more`, 'r/none']) assert.equal((await h.get(`media/${id}`)).status, 404);
  const cheap = (await h.act('import_result', { path: h.media.result, method: 'musetalk-hf', cost_usd: 0.1, wall_s: 60 })).run, dear = (await h.act('import_result', { path: h.media.result, label: 'HeyGen', cost_usd: 2 })).run;
  assert.equal((await h.act('import_result', { path: h.media.voice })).status, 422);
  await h.act('rate_run', { run_id: cheap, lip_sync: 4, realism: 4, notes: 'ok' }); let s = (await h.act('rate_run', { run_id: dear, overall: 5 })).status;
  assert.deepEqual([s.summary.best_quality, s.summary.best_value, s.summary.rated], [dear, cheap, 2]);
  assert.equal((await h.act('rate_run', { run_id: dear, overall: 6 })).status, 422);
  s = (await h.act('rate_run', { run_id: dear, overall: null })).status; assert.equal(s.runs.find(r => r.id === dear).score, undefined);
  await h.act('delete_run', { run_id: dear }); assert.ok(fs.existsSync(h.media.result), 'an imported file is never deleted');
  assert.equal(h.record().runs[0].notes, 'ok'); assert.equal(fs.statSync(`${h.folder}/lab.json`).mode & 0o777, 0o600);
});

test('a paid run needs a confirmed budget, is recorded first and is never sent twice', async t => {
  const h = await lab(t), pair = await h.sources(), sent = `${h.home}/sent`;
  // The provider command is replaced; it is first on the PATH the runner uses.
  bash(`${h.home}/.local/bin/neo`, `echo "$@" >> '${sent}'; test -f '${h.folder}/lab.json' && grep -q running '${h.folder}/lab.json' && sleep 1 && cp '${h.media.result}' "$5"`);
  const go = (confirm, request_id = randomUUID()) => h.act('start_run', { method: 'musetalk-hf', ...pair, confirm_cost_usd: confirm, request_id });
  for (const amount of [undefined, 0.1, -1, 'x']) assert.equal((await go(amount)).status, 422);
  assert.equal((await h.act('start_run', { method: 'heygen-avatar', ...pair })).status, 422);
  assert.equal((await h.act('start_run', { method: 'musetalk-hf', voice: pair.voice, confirm_cost_usd: 1 })).status, 422);
  assert.ok(!fs.existsSync(sent));
  const request = randomUUID(), first = await go(0.5, request), id = first.run; assert.ok(id, JSON.stringify(first));
  assert.equal((await go(0.5, request)).run, id, 'a repeated request is the same run');
  assert.match((await go(0.5)).error, new RegExp(id));
  // An update of the service must not end a paid job.
  await h.stop(); const again = await app('digital-human', { home: h.home }); h.get = again.get; h.post = again.post; h.stop = again.stop;
  const run = await h.until(id, ended);
  assert.equal(run.status, 'done', run.error); assert.equal(fs.readFileSync(sent, 'utf8').trim().split('\n').length, 1);
  assert.deepEqual([run.budget_usd, run.cost_usd, run.cost_note, run.normalized_input.video_codec], [0.5, undefined, '\u5b9e\u9645\u8d39\u7528\u5f85\u6838\u5b9e', 'H.264']);
  assert.equal((await h.get(`media/r/${id}`)).file, `${h.folder}/runs/${id}/result.mp4`);
  await h.act('delete_run', { run_id: id }); assert.match((await go(0.5, request)).error, /\u5df2\u5220\u9664/);
});

test('an unknown end stays unknown and blocks another payment', async t => {
  const h = await lab(t), pair = await h.sources();
  bash(`${h.home}/.local/bin/neo`, 'sleep 1; echo lost connection; exit 3');
  const start = method => h.act('start_run', { method, ...pair, confirm_cost_usd: 1, prompt: 'talks', request_id: randomUUID() }), id = (await start('musetalk-hf')).run;
  const run = await h.until(id, ended);
  assert.equal(run.status, 'interrupted'); assert.match(run.error, /lost connection/); assert.match((await start('musetalk-hf')).error, /\u6838\u5bf9/);
  // A stopped run ends its process and says that the provider may still charge.
  bash(`${h.home}/.local/bin/bl`, 'sleep 60'); const begun = await start('happywan-r2v'), other = begun.run; assert.ok(other, begun.error); await sleep(1500);
  assert.equal((await h.act('cancel_run', { run_id: other })).ok, true);
  const stopped = await h.until(other, ended); assert.equal(stopped.status, 'cancelled'); assert.equal(stopped.can_resume, undefined);
});

test('a private receipt of an accepted task can be resumed, nothing else', async t => {
  const home = fs.realpathSync(fs.mkdtempSync('/tmp/neo-app-')), folder = `${home}/.neo/data/app/digital-human`, id = 'r-1230-084649-0f5c', receipt = `${folder}/runs/${id}/videoretalk-receipt.json`;
  privateFile(`${folder}/lab.json`, JSON.stringify({ version: 1, sources: [], runs: [{ id, method: 'videoretalk-bailian', status: 'failed', created_at: '2026-12-30T13:46:49Z' }, { id: 'r-1230-084650-0f5d', method: 'musetalk-hf', status: 'running', created_at: '2026-12-30T13:46:49Z' }] }));
  const h = await lab(t, { home }), resumable = async () => (await h.get('api/status')).body.runs[0].can_resume === true;
  assert.equal((await h.get('api/status')).body.runs[1].status, 'interrupted');
  const write = (state, mode = 0o600) => { privateFile(receipt, JSON.stringify({ state, task_id: '12345678-aaaa-bbbb-cccc-123456789abc' })); fs.chmodSync(receipt, mode); };
  assert.equal(await resumable(), false); assert.equal((await h.act('resume_run', { run_id: id })).status, 422);
  write('RUNNING', 0o644); assert.equal(await resumable(), false); write('RUNNING'); assert.equal(await resumable(), true); write('FAILED'); assert.equal(await resumable(), false);
  fs.writeFileSync(`${folder}/lab.json`, '{broken'); await h.stop(); const again = await app('digital-human', { home }); h.stop = again.stop; h.post = again.post;
  assert.equal((await h.act('add_source', { path: h.media.voice })).status, 422); assert.equal(fs.readFileSync(`${folder}/lab.json`, 'utf8'), '{broken', 'an unreadable record is left alone');
});

test('the paired node gets checked copies and one launch', async t => {
  const disk = new Map(), launches = []; let done = false, media;
  const text = v => ({ exitCode: 0, stdout: v, stderr: '' }), name = c => c.match(/'([^']+)'/)[1];
  const node = await fake(({ body: { command: c } }) => {
    const answer = v => ({ data: { answer: JSON.stringify({ result: JSON.stringify(v) }) } });
    if (c.startsWith('fs -- ')) { const [, verb, file, data] = c.match(/^fs -- (\w+) '([^']+)' -- (.*)$/s); disk.set(file, (verb === 'write' ? '' : disk.get(file)) + data); return answer({ bytesWritten: data.length }); }
    c = c.replace('exec -- run -- ', '');
    if (c.includes('$HOME')) return answer(text('/Users/node'));
    if (c.includes('base64 -D')) { const [, from, to] = c.match(/-i '([^']+)' -o '([^']+)'/), data = Buffer.from(disk.get(from), 'base64'); disk.set(to, data); return answer(text(`${createHash('sha256').update(data).digest('hex')} ${to}`)); }
    if (c.includes('nohup')) { launches.push(c); done = true; return answer(text('')); }
    if (c.startsWith('test -d')) return answer(text(done ? '0' : 'pending'));
    if (c.startsWith('wc -c')) return answer(text(`${media.length}\n${createHash('sha256').update(media).digest('hex')} x`));
    if (c.startsWith('/bin/dd')) { const skip = Number(c.match(/skip=(\d+)/)[1]); return answer(text(media.subarray(skip * 196608, (skip + 1) * 196608).toString('base64'))); }
    return answer(text('{"ok":true}'));
  });
  const h = await lab(t, { env: { NEO_APP_HOST_PORT: node.port } }); t.after(() => node.close()); media = fs.readFileSync(h.media.result);
  const id = (await h.act('start_run', { method: 'gnm-v4-worknode', ...await h.sources() })).run, run = await h.until(id, ended);
  assert.equal(run.status, 'done', run.error); assert.equal(launches.length, 1); assert.ok(launches[0].includes(`gnm-runs/${id}`));
  const video = [...disk].find(([k]) => k.endsWith('/video.mp4'))[1]; assert.equal(video.toString('latin1', 4, 8), 'ftyp');
  assert.equal(node.calls[0].path, '/_neo/native/digital-human/paired-node/invoke'); assert.ok(fs.readFileSync(`${h.folder}/runs/${id}/result.mp4`).equals(media));
});
