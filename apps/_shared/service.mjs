// What every mini app service shares. `neo app` puts this file in each package.
// - serve(): loopback HTTP for Neo.app only. Neo.app checks who asks and puts
//   it in the path: /owner/... or /guest/...
// - native(): the few things only Neo.app can do (screen, desktop, paired node).
import { timingSafeEqual } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';

/** A problem the person can act on; its message is shown to them. */
export class UserError extends Error { constructor(message, status = 422) { super(message); this.status = status; } }
export const fail = (message, status) => { throw new UserError(message, status); };
/** Answers a fetch or a media request with a file; Neo.app streams it. */
export class FileReply { constructor(path) { this.path = path; } }

const runFile = () => JSON.parse(fs.readFileSync(process.env.NEO_APP_RUN, 'utf8'));
export const dataFolder = () => process.env.NEO_APP_DATA;
export const neoHome = () => process.env.NEO_HOME || `${process.env.HOME}/.neo`;

const read = (request, limit) => new Promise((done, reject) => {
  const parts = []; let size = 0;
  request.on('data', d => { size += d.length; if (size > limit) { reject(new UserError('内容太大', 413)); request.destroy(); } else parts.push(d); });
  request.on('end', () => done(Buffer.concat(parts))); request.on('error', reject);
});

/**
 * routes: { 'GET api/status': ({ who }) => object, 'POST api/x': ({ who, body }) => object,
 *           'GET media': ({ who, id }) => new FileReply(path) }
 */
export function createService(routes, { id, token, limit = 128_000 }) {
  const expected = Buffer.from(`Bearer ${token}`);
  return http.createServer(async (request, response) => {
    const reply = (status, body, headers = {}) => { response.writeHead(status, { 'content-type': 'application/json; charset=utf-8', ...headers }); response.end(body === undefined ? '' : JSON.stringify(body)); };
    try {
      const given = Buffer.from(request.headers.authorization ?? '');
      if (given.length !== expected.length || !timingSafeEqual(given, expected)) return reply(401);
      if (request.url === '/health') return reply(200, { id });
      const [, who, area, ...rest] = request.url.split('/'), name = rest.join('/');
      if (who !== 'owner' && who !== 'guest') return reply(404);
      const route = routes[area === 'media' ? `${request.method} media` : `${request.method} ${area}/${name}`];
      if (!route) return reply(404);
      let body;
      if (request.method === 'POST') {
        try { body = JSON.parse(await read(request, limit)); } catch (e) { throw e instanceof UserError ? e : new UserError('invalid request', 400); }
        if (!body || typeof body !== 'object' || Array.isArray(body)) throw new UserError('invalid request', 400);
      }
      const answer = await route({ who, body, id: name });
      if (answer === null || answer === undefined) return reply(404);
      return answer instanceof FileReply ? reply(200, undefined, { 'x-neo-file': encodeURIComponent(answer.path) }) : reply(200, answer);
    } catch (e) {
      const known = e instanceof UserError;
      if (!known) console.error(e);
      if (!response.headersSent) reply(known ? e.status : 500, { error: known ? e.message : '出错了，请再试一次' });
    }
  });
}
export function serve(routes, options = {}) {
  const { port, token } = runFile();
  return createService(routes, { id: process.env.NEO_APP_ID, token, ...options }).listen(port, '127.0.0.1');
}

/** Asks Neo.app, which allows only what this app's mini-app.json lists in `native`. */
export async function native(ability, operation, input = {}, timeout = 60_000) {
  const { token } = runFile();
  let response;
  try {
    response = await fetch(`http://127.0.0.1:${process.env.NEO_APP_HOST_PORT || 6767}/_neo/native/${process.env.NEO_APP_ID}/${ability}/${operation}`, {
      method: 'POST', headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' }, body: JSON.stringify(input), signal: AbortSignal.timeout(timeout),
    });
  } catch { throw new UserError('Neo.app 没有回应，请确认它正在运行', 503); }
  const answer = await response.json().catch(() => ({}));
  if (!response.ok) throw new UserError(answer.error || 'Neo.app 没有完成这个操作', response.status);
  return answer;
}
