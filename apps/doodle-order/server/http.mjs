// Loopback HTTP for Neo.app only. Every request carries the token from
// run.json; Neo.app adds who is asking in the path: /owner/... or /guest/...
import { timingSafeEqual } from 'node:crypto';
import http from 'node:http';
import { artistView, command, ownerView, upload } from './api.mjs';
import { UserError } from './errors.mjs';
import { MAX_PIECE, mediaFile } from './media.mjs';

const read = (request, limit) => new Promise((done, reject) => {
  const parts = []; let size = 0;
  request.on('data', d => { size += d.length; if (size > limit) { reject(new UserError('内容太大')); request.destroy(); } else parts.push(d); });
  request.on('end', () => done(Buffer.concat(parts))); request.on('error', reject);
});
const parse = data => { try { const v = JSON.parse(data); if (v && typeof v === 'object') return v; } catch {} throw new UserError('invalid request'); };

export function createServer(db, { id, token }, run) {
  const expected = Buffer.from(`Bearer ${token}`);
  return http.createServer(async (request, response) => {
    const reply = (status, body, headers = {}) => { response.writeHead(status, { 'content-type': 'application/json; charset=utf-8', ...headers }); response.end(body === undefined ? '' : JSON.stringify(body)); };
    try {
      const given = Buffer.from(request.headers.authorization ?? '');
      if (given.length !== expected.length || !timingSafeEqual(given, expected)) return reply(401);
      if (request.url === '/health') return reply(200, { id });
      const [, who, area, ...rest] = request.url.split('/'), route = `${request.method} ${area}/${rest.join('/')}`;
      if (who !== 'owner' && who !== 'guest') return reply(404);
      if (route === 'GET api/status') return reply(200, who === 'owner' ? ownerView(db) : artistView(db));
      if (route === 'POST api/command') return reply(200, await command(db, who, parse(await read(request, 128_000)), run));
      if (route === 'POST api/upload' && who === 'guest') return reply(200, upload(db, request.headers, await read(request, MAX_PIECE)));
      if (request.method === 'GET' && area === 'media') {
        const file = mediaFile(db, rest.join('/'), who === 'guest');
        return file ? reply(200, undefined, { 'x-neo-file': file }) : reply(404);
      }
      return reply(404);
    } catch (e) {
      if (!(e instanceof UserError)) console.error(e);
      if (!response.headersSent) reply(e instanceof UserError ? 422 : 500, { error: e instanceof UserError ? e.message : '出错了，请再试一次' });
    }
  });
}
