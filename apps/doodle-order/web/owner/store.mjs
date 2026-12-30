// The page's copy of the data, and every call to the server.
import { toast } from './dom.mjs';
const HEAD = { 'x-neo-app': '1' };
export const store = { state: null, guest: false, changed: () => {} };
async function call(path, body) {
  const r = await fetch(path, { method: body ? 'POST' : 'GET', credentials: 'same-origin', cache: 'no-store', headers: body ? { ...HEAD, 'content-type': 'application/json' } : HEAD, body: body && JSON.stringify(body) });
  if (r.status === 401) { location.reload(); throw Error('需要登录'); }
  const out = await r.json().catch(() => ({}));
  if (!r.ok) throw Error(out.error || `没有成功（${r.status}）`);
  return out;
}
export const getStatus = () => call('api/status');
export async function command(name, args = {}) {
  const out = await call('api/command', { command: name, args });
  store.state = out.status; store.changed();
  return out;
}
/** Neo.app owns guest links; this only asks. action: new | revoke, or none to read. */
export async function guestLink(action) {
  const out = await call('_host/guest', action && { action });
  store.guest = out.active; store.changed();
  return out;
}
export const act = (name, args, done) => command(name, args).then(r => { if (done) toast(done); return r; }).catch(e => { toast(e.message); return null; });
