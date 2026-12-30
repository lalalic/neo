// The artist's page: her orders, steps, files, and her decision to publish.
import { TEXT } from './text.mjs';

const HEAD = { 'x-neo-app': '1' }, CHUNK = 4 * 1024 * 1024;
const $ = id => document.getElementById(id);
let lang = navigator.language.startsWith('zh') ? 'zh' : 'en', state = null, seen = '', busy = false;
try { lang = localStorage.getItem('doodle-lang') === 'zh' ? 'zh' : localStorage.getItem('doodle-lang') === 'en' ? 'en' : lang; } catch {}
const t = () => TEXT[lang];
function h(tag, attrs = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) { if (v === undefined || v === null || v === false) continue; if (k.startsWith('on')) el.addEventListener(k.slice(2), v); else if (k === 'checked') el.checked = v; else el.setAttribute(k, v === true ? '' : v); }
  for (const c of kids.flat(Infinity)) if (c !== null && c !== undefined && c !== false) el.append(c);
  return el;
}
function toast(text) { const e = $('toast'); e.textContent = text; e.hidden = false; clearTimeout(toast.id); toast.id = setTimeout(() => (e.hidden = true), 3500); }
const money = n => `$${Number.isInteger(n) ? n : n.toFixed(2)}`;
const day = d => d ? new Date(d + 'T12:00:00').toLocaleDateString(lang === 'zh' ? 'zh-CN' : 'en-CA', { weekday: 'short', month: 'short', day: 'numeric' }) : '';
async function call(name, options = {}) {
  const r = await fetch(name, { credentials: 'same-origin', cache: 'no-store', ...options, headers: { ...HEAD, ...options.headers } });
  const body = await r.json().catch(() => ({}));
  if (r.status === 401) throw Object.assign(Error(t().closed), { closed: true });
  if (!r.ok) throw Error(body.error || t().err);
  return body;
}
const post = (name, body) => call(name, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
async function act(command, args) {
  try { const r = await post('api/command', { command, args }); state = r.status; render(); return true; } catch (e) { fail(e); render(); return false; }
}
function fail(e) { if (e.closed) { state = null; $('view').replaceChildren(h('section', { class: 'ticket' }, h('p', {}, e.message))); } else toast(e.message || t().err); }

async function upload(order, files) {
  busy = true;
  const bar = $('bar-' + order.id), label = $('up-' + order.id);
  try {
    for (const file of files) {
      if (!['image/png', 'image/jpeg', 'video/mp4', 'video/quicktime'].includes(file.type)) { toast(t().bad); continue; }
      const id = [...crypto.getRandomValues(new Uint8Array(16))].map(b => b.toString(16).padStart(2, '0')).join('');
      bar.hidden = false; label.textContent = `${t().up} ${file.name}`;
      for (let at = 0; at < file.size; at += CHUNK) {
        const r = await call('api/upload', { method: 'POST', body: await file.slice(at, at + CHUNK).arrayBuffer(), headers: { 'content-type': 'application/octet-stream', 'x-app-order': order.id, 'x-app-upload': id, 'x-app-type': file.type, 'x-app-offset': at, 'x-app-total': file.size } });
        bar.value = Math.min(1, (at + CHUNK) / file.size);
        if (r.status) state = r.status;
      }
    }
  } catch (e) { fail(e); if (e.closed) { busy = false; return; } }
  busy = false; render();
}
function choice(o) {
  return [h('h3', {}, t().pub), h('p', { class: 'muted' }, t().pubinfo), h('div', { class: 'choice' },
    h('button', { type: 'button', 'aria-pressed': String(o.may_publish === true), onclick: () => act('set_may_publish', { order_id: o.id, value: true }) }, t().yes),
    h('button', { type: 'button', 'aria-pressed': String(o.may_publish === false), onclick: () => act('set_may_publish', { order_id: o.id, value: false }) }, t().no))];
}
function gallery(o, edit) {
  return h('div', { class: 'art' }, o.art.map(a => h('div', {}, a.kind === 'image' ? h('img', { src: a.url, alt: '' }) : h('video', { src: a.url, controls: true, playsinline: true, preload: 'metadata' }),
    edit && h('button', { type: 'button', onclick: () => act('remove_art', { order_id: o.id, art_id: a.id }) }, t().remove))));
}
function ticket(o) {
  const image = o.art.some(a => a.kind === 'image'), missing = !image ? t().needArt : o.may_publish === null ? t().needPub : '';
  return h('section', { class: 'ticket' },
    h('div', { class: 'top' }, h('span', {}, `${o.series} · ${t().ep(o.number)}`), h('span', { class: 'pay' }, money(o.reward))),
    h('h2', {}, o.title), o.due && h('p', { class: 'muted' }, `${t().due}: ${day(o.due)}`), h('p', {}, o.brief),
    o.redo_note && h('div', { class: 'note' }, h('strong', {}, t().change), h('p', {}, o.redo_note)),
    o.items.length > 0 && h('h3', {}, t().steps),
    o.items.map(i => h('label', { class: 'step' }, h('input', { type: 'checkbox', checked: i.done, onchange: e => act('set_item', { order_id: o.id, item_id: i.id, done: e.target.checked }) }), h('span', {}, i.text))),
    h('h3', {}, t().files), gallery(o, true),
    h('label', { class: 'file' }, t().add, h('input', { type: 'file', multiple: true, accept: 'image/png,image/jpeg,video/mp4,video/quicktime', onchange: e => upload(o, [...e.target.files]) })),
    h('p', { class: 'muted', id: 'up-' + o.id, role: 'status' }), h('progress', { id: 'bar-' + o.id, max: 1, value: 0, hidden: true }),
    choice(o), h('button', { type: 'button', class: 'go', disabled: Boolean(missing), onclick: async () => { if (confirm(t().sure) && await act('hand_in', { order_id: o.id })) toast(t().sent); } }, t().hand),
    missing && h('p', { class: 'muted' }, missing));
}
function render() {
  document.documentElement.lang = lang === 'zh' ? 'zh-CN' : 'en'; $('lang').textContent = t().lang;
  if (!state) return;
  seen = JSON.stringify(state);
  const open = state.orders.filter(o => o.status === 'sent').sort((a, b) => (a.due || '9').localeCompare(b.due || '9')), past = state.orders.filter(o => o.status !== 'sent').reverse();
  $('view').replaceChildren(...(open.length ? open.map(ticket) : [h('section', { class: 'ticket' }, h('p', {}, t().none))]),
    ...(past.length ? [h('h3', {}, t().past), h('div', { class: 'done' }, past.map(o => h('div', {}, h('div', { class: 'line' }, h('strong', {}, `${o.number}. ${o.title}`), h('span', {}, `${o.status === 'accepted' ? t().ok : t().waiting} · ${money(o.reward)} ${o.paid ? t().paid : t().unpaid}`)), gallery(o, false), h('details', {}, h('summary', {}, o.may_publish ? t().shared : t().priv), choice(o)))))] : []));
}
$('lang').addEventListener('click', () => { lang = lang === 'zh' ? 'en' : 'zh'; try { localStorage.setItem('doodle-lang', lang); } catch {} if (state) render(); else { document.documentElement.lang = lang === 'zh' ? 'zh-CN' : 'en'; $('lang').textContent = t().lang; start(); } });
async function refresh() { if (busy || (state && document.hidden)) return; try { const next = await call('api/status'); if (!busy && JSON.stringify(next) !== seen) { state = next; render(); } } catch (e) { if (e.closed || !state) fail(e); } }
async function start() {
  const key = new URLSearchParams(location.hash.slice(1)).get('key');
  if (key) { history.replaceState(null, '', location.pathname); try { await post('_host/enter', { key }); } catch (e) { fail(e); return; } }
  await refresh();
}
render(); start(); setInterval(refresh, 20000); document.addEventListener('visibilitychange', refresh);
