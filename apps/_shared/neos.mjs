// Private machine calls to the local Neos service (image generation).
// Its key stays on this Mac: only this service reads it, never the page.
import fs from 'node:fs';
import http from 'node:http';
import { fail, neoHome } from '#service';

function key() {
  try {
    const file = `${neoHome()}/data/app/personal-browser/dots-upstream.key`, info = fs.lstatSync(file);
    const text = info.isFile() && !(info.mode & 0o077) && info.size <= 80 ? fs.readFileSync(file, 'utf8').trim() : '';
    if (/^[0-9a-f]{64}$/.test(text)) return text;
  } catch {}
  return fail('Neos 服务暂不可用', 503);
}
const post = (name, secret, command, { timeout, max }) => new Promise((done, reject) => {
  const body = JSON.stringify(command);
  const request = http.request({
    host: '127.0.0.1', port: process.env.NEO_NEOS_PORT || 8990, path: `/dots/_machine/${name}`, method: 'POST', timeout,
    headers: { host: 'my.neo.qili2.com', 'x-neo-personal-gateway': secret, 'content-type': 'application/json', 'content-length': Buffer.byteLength(body) },
  }, response => {
    const parts = []; let size = 0;
    response.on('data', d => { size += d.length; if (size > max) response.destroy(Error('too large')); else parts.push(d); });
    response.on('error', reject);
    response.on('end', () => done({ status: response.statusCode, type: response.headers['content-type'] ?? '', text: Buffer.concat(parts).toString() }));
  });
  request.on('timeout', () => request.destroy(Error('timeout'))); request.on('error', reject);
  request.end(body);
});
/** Returns { status, body }. Network trouble is 503 so that a page keeps its input. */
export async function neos(name, command, { timeout = 12_000, max = 7_100_000 } = {}) {
  const secret = key(), answer = await post(name, secret, command, { timeout, max }).catch(() => fail('Neos 服务暂不可用', 503));
  if (!answer.type.startsWith('application/json')) return { status: answer.status >= 400 ? answer.status : 502, body: {} };
  try { return { status: answer.status, body: JSON.parse(answer.text) }; } catch { return { status: 502, body: {} }; }
}
