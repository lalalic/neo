import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { app } from '../../_shared/test/harness.mjs';

const write = (file, text) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); };
const doc = (extra = 'type: markcut\n') => `---\n${extra}title: "Keep working"\nstatus: VERIFIED\n---\n# video\n`;

test('collects only its own .mc.md files from the Neo Projects folder, and reads them safely', async t => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'neo-root-')));
  write(`${root}/market/.market/capture/a.mc.md`, doc());
  write(`${root}/market/b.MC.md`, doc('type: record-plan\n'));
  write(`${root}/vlog/c.mc.md`, doc(''));
  write(`${root}/vlog/plain.md`, doc());
  write(`${root}/vlog/node_modules/x/d.mc.md`, doc());
  write(`${root}/vlog/.git/e.mc.md`, doc());
  write(`${root}/../outside-${path.basename(root)}.mc.md`, doc());
  fs.symlinkSync(`${root}/../outside-${path.basename(root)}.mc.md`, `${root}/vlog/link.mc.md`);
  // A stand-in for the Markcut CLI: `inspect FILE --tracks --output OUT` and `verify FILE`.
  const bin = `${root}/../markcut-${path.basename(root)}`;
  write(bin, `#!/usr/bin/env node
const [cmd, file, , , out] = process.argv.slice(2);
if (cmd === 'inspect') require('fs').writeFileSync(out, JSON.stringify({ fps: 24, durationSeconds: 30.5, unassigned: [], diagnostics: [],
  tracks: [{ trackId: 'picture.main', category: 'picture', occurrences: [{}], coverage: { coveredSeconds: 30.5, coverageRatio: 1, overlapSeconds: 0, gaps: [] } },
           { trackId: 'sound.dictation', category: 'sound', occurrences: [{}, {}], coverage: { coveredSeconds: 9, coverageRatio: 0.3, overlapSeconds: 2.9, gaps: [{}, {}] } }] }));
else if (file.endsWith('a.mc.md')) console.log('File: ' + file + '\\n✅ Valid');
else { console.log('❌ Missing local asset: x.wav'); process.exit(1); }
`);
  fs.chmodSync(bin, 0o755);
  const markcut = await app('markcut', { env: { NEO_ROOT: root, MARKCUT_BIN: bin } });
  t.after(async () => { await markcut.stop(); markcut.remove(); fs.rmSync(root, { recursive: true, force: true }); fs.rmSync(`${root}/../outside-${path.basename(root)}.mc.md`, { force: true }); fs.rmSync(bin, { force: true }); });

  const list = (await markcut.get('api/files')).body;
  assert.equal(list.root, root);
  assert.deepEqual(list.kinds, [{ ext: '.mc.md', type: 'markcut', label: 'Markcut 视频稿' }]);
  const byPath = Object.fromEntries(list.files.map(f => [f.path, f]));
  assert.deepEqual(Object.keys(byPath).sort(), ['market/.market/capture/a.mc.md', 'market/b.MC.md', 'vlog/c.mc.md']);
  assert.deepEqual([byPath['market/.market/capture/a.mc.md'].check, byPath['market/b.MC.md'].check, byPath['vlog/c.mc.md'].check], ['ok', 'wrong_type', 'no_type']);
  assert.deepEqual(byPath['market/.market/capture/a.mc.md'].summary, { title: 'Keep working', status: 'VERIFIED', capture_id: null, product: null });
  assert.equal(byPath['vlog/c.mc.md'].project, 'vlog');

  const one = (await markcut.post('api/file', { path: 'market/.market/capture/a.mc.md' })).body;
  assert.equal(one.data.type, 'markcut'); assert.match(one.text, /# video/);
  for (const [bad, status] of [['../x.mc.md', 403], ['vlog/plain.md', 403], ['vlog/link.mc.md', 404], ['/etc/hosts', 400], ['vlog/none.mc.md', 404]]) {
    assert.equal((await markcut.post('api/file', { path: bad })).status, status, bad);
  }

  const tracks = (await markcut.post('api/tracks', { path: 'market/.market/capture/a.mc.md' })).body;
  assert.equal(tracks.duration_s, 30.5);
  assert.deepEqual(tracks.tracks[1], { id: 'sound.dictation', category: 'sound', clips: 2, covered_s: 9, coverage: 0.3, overlap_s: 2.9, gaps: 2 });
  assert.deepEqual(fs.readdirSync(markcut.files), [], 'the inspect output is removed');
  assert.equal((await markcut.post('api/verify', { path: 'market/.market/capture/a.mc.md' })).body.valid, true);
  const failed = (await markcut.post('api/verify', { path: 'vlog/c.mc.md' })).body;
  assert.deepEqual([failed.valid, failed.problems], [false, ['❌ Missing local asset: x.wav']]);
  assert.equal((await markcut.post('api/tracks', { path: 'vlog/link.mc.md' })).status, 404);
});
