// Markcut video documents (.mc.md) in the Neo Projects folder: the service
// collects them, and runs the Markcut CLI to measure their tracks and verify
// them. It only reads; rendering stays with Markcut and the agents.
import { execFile } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileRoutes, readFile } from '#files';
import { dataFolder, fail, serve } from '#service';

const summarize = data => ({
  title: data.title || null, status: data.status || null,
  capture_id: data.capture_id || null, product: data.product || null,
});
const markcutBin = () => [process.env.MARKCUT_BIN, '/opt/homebrew/bin/markcut', '/usr/local/bin/markcut'].find(f => f && fs.existsSync(f));

function markcut(args, cwd, timeout = 60_000) {
  const bin = markcutBin();
  if (!bin) fail('这台电脑上找不到 markcut 命令', 503);
  // markcut is a Node script: give it this Node and the usual tool folders.
  const PATH = [path.dirname(process.execPath), '/opt/homebrew/bin', '/usr/local/bin', '/usr/bin', '/bin'].join(':');
  return new Promise(done => execFile(bin, args, { cwd, timeout, maxBuffer: 8_000_000, env: { HOME: process.env.HOME, PATH } },
    (error, stdout, stderr) => done({ ok: !error, code: error?.code ?? 0, out: String(stdout), err: String(stderr) })));
}

async function tracks(body) {
  const file = readFile(body.path);
  const out = path.join(dataFolder(), `inspect-${process.pid}-${Date.now()}.json`);
  try {
    const r = await markcut(['inspect', file.absolute, '--tracks', '--output', out], path.dirname(file.absolute));
    if (!fs.existsSync(out)) fail(`Markcut 读不了这份稿子：${(r.err || r.out).trim().split('\n').slice(-3).join(' ')}`);
    const d = JSON.parse(fs.readFileSync(out, 'utf8'));
    return {
      path: file.path, fps: d.fps ?? null, duration_s: d.durationSeconds ?? null,
      tracks: (d.tracks || []).map(t => ({ id: t.trackId, category: t.category ?? null, clips: t.occurrences?.length ?? 0,
        covered_s: t.coverage?.coveredSeconds ?? null, coverage: t.coverage?.coverageRatio ?? null,
        overlap_s: t.coverage?.overlapSeconds ?? 0, gaps: t.coverage?.gaps?.length ?? 0 })),
      unassigned: d.unassigned?.length ?? 0, diagnostics: (d.diagnostics || []).slice(0, 40),
    };
  } finally { fs.rmSync(out, { force: true }); }
}

async function verify(body) {
  const file = readFile(body.path);
  const r = await markcut(['verify', file.absolute], path.dirname(file.absolute));
  const lines = `${r.out}\n${r.err}`.split('\n').map(l => l.trimEnd()).filter(Boolean);
  return { path: file.path, valid: r.ok && lines.some(l => l.includes('Valid')), problems: lines.filter(l => l.startsWith('❌')).slice(0, 60), output: lines.slice(-12) };
}

serve({
  ...fileRoutes({ summarize }),
  'POST api/tracks': ({ body }) => tracks(body),
  'POST api/verify': ({ body }) => verify(body),
});
