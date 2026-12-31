// The files a mini app owns in the Neo Projects folder (NEO_ROOT). Its
// mini-app.json lists them in `files`, each by a compound extension such as
// `.rp.json`; the Harness refuses two apps claiming one extension
// (`neo app files`). Each app collects its own files here, so no list is kept
// anywhere else. A `type` written inside each file is a light check against a
// file renamed to the wrong extension.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { fail, neoHome } from './service.mjs';

/** NEO_ROOT in the documented order: the variable, `workspace.neoRoot` in config.toml, the legacy file, ~/Workspace. */
export function neoRoot() {
  if (process.env.NEO_ROOT) return path.resolve(process.env.NEO_ROOT);
  try {
    const toml = fs.readFileSync(path.join(neoHome(), 'config.toml'), 'utf8');
    const section = /^\[workspace\]\s*$([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(toml)?.[1] ?? '';
    const value = /^\s*neoRoot\s*=\s*"((?:[^"\\]|\\.)*)"/m.exec(section)?.[1];
    if (value) return path.resolve(value.replace(/\\(.)/g, '$1'));
  } catch { /* not configured */ }
  try {
    const legacy = JSON.parse(fs.readFileSync(process.env.NEO_WORKSPACE_CONFIG || path.join(os.homedir(), '.config/neo/workspace.json'), 'utf8'));
    if (typeof legacy.neoRoot === 'string' && legacy.neoRoot) return path.resolve(legacy.neoRoot);
  } catch { /* none */ }
  return path.join(os.homedir(), 'Workspace');
}

/**
 * The app's own manifest. In an installed package this file sits in
 * `_shared/` beside `mini-app.json`; in the Harness folder `_shared/` is a
 * neighbour of `<id>/`. (pm2 starts the service, so argv does not name it.)
 */
function manifest() {
  const here = path.dirname(fileURLToPath(import.meta.url));
  for (const file of [path.join(here, '..', 'mini-app.json'), path.join(here, '..', process.env.NEO_APP_ID || '.', 'mini-app.json')]) {
    if (fs.existsSync(file)) return JSON.parse(fs.readFileSync(file, 'utf8'));
  }
  return {};
}
let own;
/** `[{ext, type, label}]` from this app's mini-app.json. */
export const kinds = () => (own ??= (manifest().files || []).map(k => ({ ext: k.ext, type: k.type, label: k.label ?? null })));

// Folders that never hold a person's work, and limits so one scan stays quick.
const SKIP = new Set(['.git', 'node_modules', '.build', 'build', 'dist', 'target', '.venv', 'venv', '__pycache__', '.next', '.cache', 'DerivedData', 'Pods', '.evals', '.Trash']);
const MAX_DEPTH = 12, MAX_FOLDERS = 40_000, MAX_FILES = 2_000, MAX_READ = 4 * 1024 * 1024;

const kindOf = name => { const lower = name.toLowerCase(); return kinds().filter(k => lower.endsWith(k.ext) && lower.length > k.ext.length).sort((a, b) => b.ext.length - a.ext.length)[0] || null; };

/** Top-level `key: value` pairs of Markdown front matter. */
export function frontMatter(text) {
  const block = /^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/.exec(text)?.[1];
  if (block === undefined) return null;
  const out = {};
  for (const line of block.split(/\r?\n/)) {
    const m = /^([A-Za-z_][\w-]*):\s*(.*)$/.exec(line);
    if (m) out[m[1]] = m[2].replace(/^(["'])(.*)\1$/, '$2').trim();
  }
  return out;
}

/** What the file says it is: parsed JSON, or front matter for Markdown. */
function parse(kind, text) {
  if (kind.ext.endsWith('.json')) { try { const v = JSON.parse(text); return v && typeof v === 'object' && !Array.isArray(v) ? v : null; } catch { return null; } }
  if (kind.ext.endsWith('.md')) return frontMatter(text);
  return null;
}
const check = (kind, data) => data === null ? 'unreadable' : data.type === undefined ? 'no_type' : data.type === kind.type ? 'ok' : 'wrong_type';

function entry(root, abs, stat, kind, summarize) {
  const rel = path.relative(root, abs), parts = rel.split(path.sep);
  const row = { path: rel.split(path.sep).join('/'), project: parts.length > 1 ? parts[0] : null, name: path.basename(abs), folder: parts.slice(0, -1).join('/'),
    ext: kind.ext, type: kind.type, size: stat.size, modified: stat.mtime.toISOString() };
  if (stat.size > MAX_READ) return { ...row, check: 'too_large' };
  const text = fs.readFileSync(abs, 'utf8'), data = parse(kind, text);
  row.check = check(kind, data);
  if (data && summarize) Object.assign(row, { summary: summarize(data, text, row) ?? null });
  return { row, text, data };
}

let cache = null;
/**
 * Every file of this app's kinds under NEO_ROOT. Links are never followed and
 * dependency and build folders are skipped. `summarize(data, text, row)` adds
 * the app's own short description of each file.
 */
export function collect({ summarize, fresh = false } = {}) {
  const root = neoRoot(), key = root;
  if (!fresh && cache?.key === key && Date.now() - cache.at < 3000) return cache.value;
  const files = [], stack = [[root, 0]];
  let folders = 0, truncated = false;
  if (kinds().length) {
    while (stack.length) {
      const [dir, depth] = stack.pop();
      if (++folders > MAX_FOLDERS) { truncated = true; break; }
      let items; try { items = fs.readdirSync(dir, { withFileTypes: true }); } catch { continue; }
      for (const item of items) {
        const abs = path.join(dir, item.name);
        if (item.isDirectory()) { if (!SKIP.has(item.name) && depth < MAX_DEPTH) stack.push([abs, depth + 1]); continue; }
        if (!item.isFile()) continue;
        const kind = kindOf(item.name);
        if (!kind) continue;
        if (files.length >= MAX_FILES) { truncated = true; break; }
        try { const e = entry(root, abs, fs.statSync(abs), kind, summarize); files.push(e.row ?? e); } catch { /* vanished or unreadable */ }
      }
    }
  }
  files.sort((a, b) => b.modified.localeCompare(a.modified) || a.path.localeCompare(b.path));
  const value = { root, kinds: kinds(), files, truncated };
  cache = { key, at: Date.now(), value };
  return value;
}

/** One of this app's files by its path inside NEO_ROOT, checked so nothing else can be read. */
export function readFile(relative, { summarize } = {}) {
  if (typeof relative !== 'string' || !relative || relative.includes('\0') || path.isAbsolute(relative)) fail('请给出项目文件夹里的文件路径', 400);
  const root = fs.realpathSync(neoRoot()), abs = path.resolve(root, relative);
  if (!abs.startsWith(root + path.sep)) fail('只能打开项目文件夹里的文件', 403);
  const kind = kindOf(path.basename(abs));
  if (!kind) fail('这个小程序不打开这种文件', 403);
  let stat; try { stat = fs.lstatSync(abs); } catch { fail('找不到这个文件', 404); }
  if (!stat.isFile()) fail('找不到这个文件', 404);
  if (fs.realpathSync(abs) !== abs) fail('只能打开项目文件夹里的文件', 403);
  const found = entry(root, abs, stat, kind, summarize);
  if (!found.row) fail('文件太大，打不开', 413);
  return { ...found.row, absolute: abs, text: found.text, data: found.data };
}

/** The two routes every app with `files` serves; its page and WebMCP tools use them. */
export function fileRoutes({ summarize } = {}) {
  return {
    'GET api/files': () => collect({ summarize }),
    // The page gets JSON as data and Markdown as text, not both, and no absolute path.
    'POST api/file': ({ body }) => {
      const { absolute, text, ...file } = readFile(body.path, { summarize });
      return file.ext.endsWith('.json') ? file : { ...file, text };
    },
  };
}
