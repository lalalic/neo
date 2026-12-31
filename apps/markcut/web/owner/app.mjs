// Markcut 小程序: the Markcut video documents (.mc.md) in the Neo Projects
// folder, collected by this app's service. The page lists them, shows one with
// its tracks (measured by `markcut inspect --tracks`) and verifies it. Every
// action is also a WebMCP tool (markcut_*), and window.neoMarkcut offers the
// same calls to browsers without native WebMCP. `#file=<path>` opens one
// file (the site takes no query on pages).

const API = './api/';
const HEADERS = { 'x-neo-app': '1' };
const CHECK = { ok: null, no_type: '没写 type: markcut', wrong_type: 'type 不是 markcut', unreadable: '没有开头的 front matter', too_large: '文件太大' };
const $ = id => document.getElementById(id);
let files = null, chosen = null, view = null; // view: { file, tracks, verify }

function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'class') el.className = v;
    else if (k === 'text') el.textContent = v;
    else el.setAttribute(k, v === true ? '' : String(v));
  }
  for (const c of children.flat()) if (c !== null && c !== undefined && c !== false) el.append(c instanceof Node ? c : String(c));
  return el;
}
function toast(text) { const t = $('toast'); t.textContent = text; t.hidden = false; clearTimeout(toast.t); toast.t = setTimeout(() => (t.hidden = true), 2600); }
const secs = s => s === null || s === undefined ? '' : `${Number(s).toFixed(1)} 秒`;

async function call(route, body) {
  const r = await fetch(API + route, body ? { method: 'POST', credentials: 'same-origin', cache: 'no-store', headers: { ...HEADERS, 'content-type': 'application/json' }, body: JSON.stringify(body) }
    : { headers: HEADERS, credentials: 'same-origin', cache: 'no-store' });
  if (r.status === 401) { location.href = '/personal/login?return=%2Fapps%2Fmarkcut%2F'; throw Error('sign in required'); }
  const answer = await r.json().catch(() => ({}));
  if (!r.ok) throw Error(answer.error || `${route} ${r.status}`);
  return answer;
}

async function load() {
  files = await call('files');
  const n = files.files.length;
  $('summary').textContent = n ? `${files.root} 里有 ${n} 份视频稿（.mc.md）${files.truncated ? '，太多了只列出一部分' : ''}` : `${files.root} 里还没有 .mc.md 视频稿`;
  const groups = new Map();
  for (const f of files.files) { const k = f.project || '（根目录）'; if (!groups.has(k)) groups.set(k, []); groups.get(k).push(f); }
  $('list').replaceChildren(...[...groups].flatMap(([project, rows]) => [h('h4', { text: project }), ...rows.map(f => h('button', {
    class: `file${f.path === chosen ? ' selected' : ''}`, 'data-path': f.path, onclick: () => choose(f.path).catch(e => toast(e.message)) },
    h('span', { class: 'name', text: f.summary?.title || f.name }),
    h('span', { class: 'meta' }, h('span', { text: f.folder ? `${f.folder.split('/').slice(1).join('/') || '.'}/${f.name}` : f.name }),
      f.summary?.status && h('span', { class: 'badge', text: f.summary.status }),
      CHECK[f.check] && h('span', { class: 'badge warn', text: CHECK[f.check] }))))]));
  if (chosen && view?.file?.path !== chosen) await choose(chosen).catch(e => toast(e.message));
  return files;
}

async function choose(path) {
  chosen = path;
  for (const b of $('list').querySelectorAll('.file')) b.classList.toggle('selected', b.dataset.path === path);
  const file = await call('file', { path });
  view = { file, tracks: null, verify: null };
  render();
  measure().catch(e => { view.tracks = { error: e.message }; render(); });
  return file;
}
async function measure() { const p = view.file.path; const t = await call('tracks', { path: p }); if (view?.file.path === p) { view.tracks = t; render(); } return t; }
async function check() { const p = view.file.path; view.verify = { running: true }; render(); const v = await call('verify', { path: p }); if (view?.file.path === p) { view.verify = v; render(); } return v; }

function render() {
  if (!view) return;
  const { file, tracks, verify } = view, fm = file.data || {};
  const facts = ['capture_id', 'product', 'status', 'priority', 'scene'].filter(k => fm[k]).map(k => h('span', { class: 'badge', text: `${k}: ${fm[k]}` }));
  $('detail').replaceChildren(
    h('h2', { text: fm.title || file.name }),
    h('p', { class: 'note', text: `${file.path} · ${(file.size / 1024).toFixed(1)} KB · ${new Date(file.modified).toLocaleString()}` }),
    h('div', { class: 'row' }, ...facts, CHECK[file.check] && h('span', { class: 'badge warn', text: CHECK[file.check] })),
    h('div', { class: 'card' }, h('h3', { text: '轨道' }),
      !tracks ? h('p', { class: 'muted', text: '正在用 Markcut 量轨道…' })
        : tracks.error ? h('p', { class: 'badge bad', text: tracks.error })
          : [h('p', { class: 'note', text: `总长 ${secs(tracks.duration_s)} · ${tracks.fps} fps${tracks.unassigned ? ` · ${tracks.unassigned} 段没有轨道` : ''}` }),
            h('table', {}, h('tr', {}, ...['轨道', '段数', '覆盖', '重叠', '空隙'].map(t => h('th', { text: t }))),
              ...tracks.tracks.map(t => h('tr', {}, h('td', { text: t.id }), h('td', { class: 'num', text: t.clips }),
                h('td', { class: 'num', text: `${secs(t.covered_s)}（${Math.round((t.coverage || 0) * 100)}%）` }),
                h('td', { class: 'num', text: t.overlap_s ? secs(t.overlap_s) : '—' }), h('td', { class: 'num', text: t.gaps || '—' })))),
            tracks.diagnostics.length ? h('ul', { class: 'problems' }, ...tracks.diagnostics.map(d => h('li', { text: typeof d === 'string' ? d : JSON.stringify(d) }))) : null]),
    h('div', { class: 'card' }, h('div', { class: 'row' }, h('h3', { text: '验证' }),
      h('button', { class: 'primary', disabled: verify?.running, text: verify?.running ? '正在验证…' : '用 Markcut 验证', onclick: () => check().catch(e => { view.verify = null; render(); toast(e.message); }) })),
      verify && !verify.running ? [h('p', { class: `badge ${verify.valid ? 'ok' : 'bad'}`, text: verify.valid ? '通过' : `没通过，${verify.problems.length} 个问题` }),
        verify.problems.length ? h('ul', { class: 'problems' }, ...verify.problems.map(p => h('li', { text: p.replace(/^❌\s*/, '') }))) : null] : null),
    h('details', { class: 'card' }, h('summary', { text: '原文' }), h('pre', { text: file.text })));
}

$('refresh').addEventListener('click', () => load().then(() => toast('已重新收集')).catch(e => toast(e.message)));
chosen = new URLSearchParams(location.hash.slice(1)).get('file');
window.addEventListener('hashchange', () => { const p = new URLSearchParams(location.hash.slice(1)).get('file'); if (p && p !== view?.file?.path) choose(p).catch(e => toast(e.message)); });
load().catch(e => { $('summary').textContent = '收集不了：' + e.message; });

// ---------- agent tools (WebMCP + window.neoMarkcut) ----------
const need = (args, key) => { if (!args?.[key]) throw Error(`${key} is required`); return args[key]; };
const api = Object.freeze({
  list_files: async () => files ?? load(),
  read_file: async args => { const f = await call('file', { path: need(args, 'path') }); return { path: f.path, check: f.check, size: f.size, modified: f.modified, front_matter: f.data, text: f.text }; },
  show_file: async args => { await choose(need(args, 'path')); return { shown: view.file.path }; },
  tracks: async args => call('tracks', { path: need(args, 'path') }),
  verify: async args => { const path = need(args, 'path'); if (view?.file.path === path) return check(); return call('verify', { path }); },
});
window.neoMarkcut = api;

const obj = (properties = {}, required = []) => ({ type: 'object', properties, required, additionalProperties: false });
const pathArg = obj({ path: { type: 'string', description: 'Path inside the Neo Projects folder, as list_files gives it' } }, ['path']);
const read = { readOnlyHint: true, untrustedContentHint: true };
const TOOLS = [
  ['list_files', 'List the Markcut video documents (.mc.md) in the Neo Projects folder, newest first, with project, path, title, status and whether the type check passed.', obj(), read],
  ['read_file', 'Read one Markcut video document (.mc.md): its front matter and full text.', pathArg, read],
  ['show_file', 'Show one Markcut video document in the page, with its tracks.', pathArg, { readOnlyHint: false, consequentialHint: false }],
  ['tracks', 'Measure a Markcut video document with markcut inspect --tracks: duration, and per track the clips, coverage, overlap and gaps.', pathArg, read],
  ['verify', 'Verify a Markcut video document with markcut verify: whether it parses and every local asset exists.', pathArg, read],
];
function registerWebMCP() {
  const mc = document.modelContext || navigator.modelContext;
  if (!mc?.registerTool) return false;
  for (const [name, description, inputSchema, annotations] of TOOLS) {
    try {
      const done = mc.registerTool({
        name: 'markcut_' + name, description, inputSchema, annotations,
        async execute(args) {
          try { return { content: [{ type: 'text', text: JSON.stringify(await api[name](args || {})) }] }; }
          catch (e) { return { isError: true, content: [{ type: 'text', text: String(e?.message || e) }] }; }
        },
      });
      if (done?.catch) done.catch(() => {});
    } catch { /* best effort; window.neoMarkcut stays available */ }
  }
  return true;
}
if (!registerWebMCP()) {
  let tries = 0;
  const timer = setInterval(() => { if (registerWebMCP() || ++tries >= 20) clearInterval(timer); }, 500);
}
