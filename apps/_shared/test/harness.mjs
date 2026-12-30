// Runs an app's real service against stand-ins for Neo.app, Neos and the 3D worker.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';

export async function fake(answer) {
  const calls = [], server = http.createServer(async (q, r) => {
    const parts = []; for await (const p of q) parts.push(p);
    const body = Buffer.concat(parts), call = { path: q.url, headers: q.headers, body: q.headers['content-type'] === 'application/json' ? JSON.parse(body) : body };
    calls.push(call);
    const { status = 200, type = 'application/json', data } = await answer(call);
    r.writeHead(status, { 'content-type': type }); r.end(Buffer.isBuffer(data) ? data : JSON.stringify(data ?? {}));
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  return { calls, port: server.address().port, close: () => server.close() };
}
export async function app(id, { env = {}, home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'neo-app-'))) } = {}) {
  const files = `${home}/files`, probe = http.createServer(); fs.mkdirSync(files, { recursive: true, mode: 0o700 });
  await new Promise(done => probe.listen(0, '127.0.0.1', done)); const { port } = probe.address(); probe.close();
  const token = 'test-token'; fs.writeFileSync(`${home}/run.json`, JSON.stringify({ port, token }));
  const child = spawn(process.execPath, [new URL(`../../${id}/server/main.mjs`, import.meta.url).pathname], { stdio: ['ignore', 'inherit', 'inherit'],
    env: { ...process.env, HOME: home, NEO_HOME: `${home}/.neo`, NEO_APP_ID: id, NEO_APP_RUN: `${home}/run.json`, NEO_APP_DATA: files, ...env } });
  const ask = async (method, route, body, auth = token) => {
    const r = await fetch(`http://127.0.0.1:${port}/${route}`, { method, headers: { authorization: `Bearer ${auth}` }, body: body && JSON.stringify(body) });
    const text = await r.text(), file = r.headers.get('x-neo-file');
    return { status: r.status, body: text ? JSON.parse(text) : undefined, file: file && decodeURIComponent(file) };
  };
  for (let i = 0; ; i++) { try { if ((await ask('GET', 'health')).body.id === id) break; } catch (e) { if (i > 100) throw e; } await new Promise(done => setTimeout(done, 50)); }
  return { home, files, get: route => ask('GET', `owner/${route}`), post: (route, body) => ask('POST', `owner/${route}`, body), ask,
    stop: () => new Promise(done => { child.on('exit', done); child.kill(); }), remove: () => fs.rmSync(home, { recursive: true, force: true }) };
}
export function privateFile(file, text) { fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 }); fs.writeFileSync(file, text, { mode: 0o600 }); }
export const bridge = home => privateFile(`${home}/.neo/data/app/personal-browser/dots-upstream.key`, 'd'.repeat(64));
/** A complete 1x1 PNG. */
export const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');
