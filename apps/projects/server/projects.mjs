// Neo Projects under NEO_ROOT: found by the Neo Project discovery rule, read for
// the page, and changed one file at a time. Each change is committed to that
// project's own Git, limited to the files it touched.
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fail, neoHome } from '#service';
import { parseGraph } from './graph.mjs';

const REQUIRED = ['README.md', 'AGENTS.md', 'graph.mmd'];
const PROJECT = /^[a-z][a-z0-9-]{0,38}[a-z0-9]$/;
const AGENT = /^[a-z][a-z0-9-]{0,62}$/;
const DAG_NAME = /^[a-z][a-z0-9-]{0,38}$/;
const GRAPH_FILE = /^graph(-[a-z0-9][a-z0-9-]*)?\.mmd$/;
const MAX_TEXT = 256_000;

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

const version = text => text === null ? null : createHash('sha256').update(text).digest('hex').slice(0, 16);
const readText = file => { try { return fs.readFileSync(file, 'utf8'); } catch { return null; } };
const exists = file => fs.existsSync(file);
const isDir = file => { try { return fs.lstatSync(file).isDirectory(); } catch { return false; } };

const GIT = process.env.NEO_GIT || ['/usr/bin/git', '/opt/homebrew/bin/git'].find(f => fs.existsSync(f)) || 'git';
function git(dir, args, timeout = 15_000) {
  return new Promise(done => execFile(GIT, ['-C', dir, ...args], { timeout, maxBuffer: 2_000_000 },
    (error, stdout, stderr) => done({ ok: !error, out: String(stdout).trim(), err: String(stderr || error?.message || '').trim() })));
}

/** Every direct child of NEO_ROOT with its own Git. `complete` ones are Neo Projects; others say what they lack. */
function folders(root) {
  let names = [];
  try { names = fs.readdirSync(root); } catch { return []; }
  return names.filter(n => !n.startsWith('.') && isDir(path.join(root, n)) && exists(path.join(root, n, '.git')))
    .map(name => ({ name, dir: path.join(root, name), missing: REQUIRED.filter(f => !exists(path.join(root, name, f))) }))
    .sort((a, b) => a.name.localeCompare(b.name));
}

function project(name, { complete = true } = {}) {
  if (typeof name !== 'string' || !name) fail('请选一个项目');
  const found = folders(neoRoot()).find(f => f.name === name);
  if (!found || (complete && found.missing.length)) fail(`找不到项目 ${name}`, 404);
  return found;
}

function frontmatter(text) {
  const m = /^---\r?\n([\s\S]*?)\r?\n---\s*(?:\r?\n|$)/.exec(text);
  if (!m) return null;
  const fields = {};
  for (const line of m[1].split(/\r?\n/)) {
    const f = /^([A-Za-z_][\w-]*):\s*(.*)$/.exec(line);
    if (f) fields[f[1]] = f[2].trim().replace(/^(['"])(.*)\1$/, '$2');
  }
  return fields;
}
function readme(text) {
  const lines = (text ?? '').split('\n').map(l => l.trim());
  const title = lines.find(l => /^#\s/.test(l))?.replace(/^#\s+/, '') ?? '';
  const prose = l => l && !/^(#|```|\||<|>|-{3,}|[-*+] |\d+\. |!\[)/.test(l);
  const start = lines.findIndex(prose), para = [];
  for (let i = start; i >= 0 && i < lines.length && prose(lines[i]); i++) para.push(lines[i]);
  const detail = para.join(' ').replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/[*_`]{1,3}([^*_`]+)[*_`]{1,3}/g, '$1').replace(/\s+/g, ' ').trim();
  return { title, detail: detail.length > 160 ? detail.slice(0, 157) + '…' : detail };
}
function runJson(dir) {
  const text = readText(path.join(dir, 'project.run.json'));
  if (text === null) return { declared: false };
  try { return { declared: true, value: JSON.parse(text), text }; } catch { return { declared: true, broken: true, text }; }
}
/** Graph files with the DAG names that point to them. graph.mmd is always first and always the fallback. */
function dagFiles(dir, run) {
  const graphs = run.value?.graphs && typeof run.value.graphs === 'object' ? run.value.graphs : {};
  const files = new Map([['graph.mmd', []]]);
  for (const f of fs.readdirSync(dir)) if (GRAPH_FILE.test(f)) files.set(f, files.get(f) ?? []);
  for (const [name, file] of Object.entries(graphs)) if (typeof file === 'string') files.set(file, [...(files.get(file) ?? []), name]);
  const fallback = run.value?.defaultDag && graphs[run.value.defaultDag];
  return [...files].map(([file, names]) => ({ file, names, default: fallback ? file === fallback : file === 'graph.mmd',
    defaultName: names.includes(run.value?.defaultDag) ? run.value.defaultDag : null,
    declared: file === 'graph.mmd' || names.length > 0, exists: exists(path.join(dir, file)) }));
}
const agentNames = dir => { try { return fs.readdirSync(path.join(dir, 'agents')).filter(f => f.endsWith('.agent.md')).map(f => f.slice(0, -9)).sort(); } catch { return []; } };
const count = dir => { try { return fs.readdirSync(dir).filter(n => !n.startsWith('.')).length; } catch { return 0; } };

async function summary(f) {
  const run = runJson(f.dir), info = readme(readText(path.join(f.dir, 'README.md')));
  const [last, dirty, branch] = await Promise.all([
    git(f.dir, ['log', '-1', '--format=%cI%x09%s']), git(f.dir, ['--no-optional-locks', 'status', '--porcelain']), git(f.dir, ['branch', '--show-current'])]);
  const [when, subject] = last.ok && last.out ? last.out.split('\t') : [null, null];
  return {
    name: f.name, title: info.title || f.name, detail: info.detail, missing: f.missing,
    agents: agentNames(f.dir).length, dags: f.missing.includes('graph.mmd') ? [] : dagFiles(f.dir, run).map(d => d.names.join(' / ') || d.file),
    runEnabled: run.declared && !run.broken, runs: count(path.join(f.dir, 'runs')),
    git: { branch: branch.out || null, changes: dirty.ok && dirty.out ? dirty.out.split('\n').length : 0, when, subject },
  };
}

export async function list() {
  const root = neoRoot(), all = await Promise.all(folders(root).map(summary));
  return { root, projects: all.filter(p => !p.missing.length), others: all.filter(p => p.missing.length) };
}

export async function detail(name) {
  const f = project(name), run = runJson(f.dir), known = new Set(agentNames(f.dir));
  const readmeText = readText(path.join(f.dir, 'README.md'));
  const agents = [...known].map(a => {
    const text = readText(path.join(f.dir, 'agents', `${a}.agent.md`)) ?? '', meta = frontmatter(text) ?? {};
    return { name: a, title: meta.title ?? '', description: meta.description ?? '', type: meta.type ?? '', extends: meta.extends ?? '', text, version: version(text) };
  });
  const dags = dagFiles(f.dir, run).map(d => {
    const text = readText(path.join(f.dir, d.file)), graph = parseGraph(text ?? '');
    // dag-coordinator is built into Agents Relay: it walks the project's main DAG.
    for (const n of graph.nodes) if (n.agent && !known.has(n.agent) && n.agent !== 'dag-coordinator')
      graph.problems.push({ level: 'warn', line: null, text: `agent:${n.agent} 不在 agents/ 里（如果是共享 Agent 可以忽略）` });
    return { ...d, text: text ?? '', version: version(text), graph };
  });
  return {
    ...(await summary(f)), dir: f.dir, readme: { text: readmeText ?? '', version: version(readmeText) },
    agents, dags, run: { declared: run.declared, broken: Boolean(run.broken), defaultDag: run.value?.defaultDag ?? null },
  };
}

// ---------- writing ----------

function text(value) {
  if (typeof value !== 'string') fail('内容要是文字');
  if (Buffer.byteLength(value) > MAX_TEXT) fail('内容太长', 413);
  return value.endsWith('\n') ? value : value + '\n';
}
/** Saves only if the file is still what the page last read: a stale page never overwrites someone else's edit. */
function write(file, value, expected) {
  const now = readText(file);
  if (expected !== undefined && version(now) !== (expected ?? null)) fail('这个文件刚在别处改过，请刷新后再改', 409);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const temp = `${file}.${process.pid}.tmp`;
  fs.writeFileSync(temp, value); fs.renameSync(temp, file);
}
/** Commits exactly these paths, whatever else is staged or changed in the project. */
async function commit(dir, files, message) {
  const present = files.filter(f => exists(path.join(dir, f))), gone = files.filter(f => !present.includes(f));
  const steps = [];
  if (present.length) steps.push(await git(dir, ['add', '-A', '--', ...present]));
  if (gone.length) steps.push(await git(dir, ['rm', '-q', '--cached', '--ignore-unmatch', '--', ...gone]));
  const staged = await git(dir, ['diff', '--cached', '--name-only', '--', ...files]);
  const failed = [...steps, staged].find(r => !r.ok);
  if (failed) return { committed: false, why: failed.err.split('\n')[0].slice(0, 200) };
  if (!staged.out) return { committed: true, unchanged: true };
  const done = await git(dir, ['commit', '-q', '-m', message, '--', ...staged.out.split('\n')]);
  return done.ok ? { committed: true } : { committed: false, why: done.err.split('\n')[0].slice(0, 200) };
}
// One change at a time, so two saves never race for the same Git index.
let queue = Promise.resolve();
const serial = work => { const next = queue.then(work, work); queue = next.catch(() => {}); return next; };
async function after(f, files, message) { return { ...(await commit(f.dir, files, message)), project: await detail(f.name) }; }

async function createNow({ name, title, description, agent = 'main' } = {}) {
  if (typeof name !== 'string' || !PROJECT.test(name)) fail('项目名用小写字母、数字和 -，2 到 40 个字符，字母开头');
  if (typeof agent !== 'string' || !AGENT.test(agent)) fail('第一个 agent 的名字用小写字母、数字和 -');
  const root = neoRoot(), dir = path.join(root, name);
  if (!isDir(root)) fail(`项目文件夹 ${root} 不存在`);
  if (exists(dir)) fail(`${name} 已经有了`, 409);
  const heading = String(title ?? '').trim().slice(0, 80) || name, about = String(description ?? '').trim().slice(0, 500);
  const files = {
    'README.md': `# ${heading}\n\n${about || '这个项目做什么，交付什么。'}\n\nThe Agent DAG is \`graph.mmd\`; the project's Agents are in \`agents/\`.\n`,
    'AGENTS.md': `# ${heading}: development notes\n\nThis is a Neo Project. Change its Graph, Agents and contracts by the Neo Project Skill (\`neo-project\`). Private Runs go in \`runs/\`, which Git ignores.\n`,
    'graph.mmd': `flowchart TD\n    ${agent.replace(/-/g, '_')}[agent:${agent}]\n`,
    [`agents/${agent}.agent.md`]: `---\nname: ${agent}\ndescription: ${(about.split('\n')[0] || `First stage of ${heading}`).replace(/[\r\n]/g, ' ')}\ntype: worker\n---\n\n# ${agent}\n\nThe stage's responsibility, the files it reads, the outputs it owns and its Exit Gate.\n`,
    '.gitignore': 'runs/\n',
  };
  fs.mkdirSync(dir);
  try {
    for (const [file, value] of Object.entries(files)) write(path.join(dir, file), value);
    const init = await git(dir, ['init', '-q', '-b', 'main']);
    if (!init.ok) fail(`git init 没有成功：${init.err}`, 500);
  } catch (e) { fs.rmSync(dir, { recursive: true, force: true }); throw e; }
  return after({ name, dir }, Object.keys(files), `Create ${name} from the Neo projects page`);
}

/** Moves the whole folder, private runs included, to the Trash; nothing is erased. */
async function removeNow({ name, confirm } = {}) {
  const f = project(name);
  if (confirm !== name) fail(`要删除，请原样输入项目名 ${name} 确认（工具调用时填在 confirm）`);
  const trash = path.join(os.homedir(), '.Trash'); fs.mkdirSync(trash, { recursive: true });
  const to = path.join(trash, `${name}-${new Date().toISOString().replace(/[:.]/g, '-')}`);
  try { fs.renameSync(f.dir, to); } catch (e) { fail(`没法移到废纸篓：${e.code || e.message}`, 500); }
  return { removed: name, trash: to, ...(await list()) };
}

async function saveReadmeNow({ project: name, text: value, version: expected } = {}) {
  const f = project(name), body = text(value);
  if (!body.trim()) fail('README 不能是空的');
  write(path.join(f.dir, 'README.md'), body, expected ?? null);
  return after(f, ['README.md'], 'Edit README from the Neo projects page');
}

async function saveAgentNow({ project: name, name: agent, text: value, version: expected } = {}) {
  const f = project(name);
  if (typeof agent !== 'string' || !AGENT.test(agent)) fail('agent 名字用小写字母、数字和 -');
  const body = text(value ?? `---\nname: ${agent}\ndescription: \ntype: worker\n---\n\n# ${agent}\n`), meta = frontmatter(body);
  if (!meta) fail('agent 文件要以 --- 开头的 frontmatter 开始');
  if (meta.name !== agent) fail(`frontmatter 的 name 要和文件名一样：${agent}`);
  const file = `agents/${agent}.agent.md`, isNew = !exists(path.join(f.dir, file));
  if (isNew && expected) fail(`${agent} 已经不在了，请刷新`, 409);
  write(path.join(f.dir, file), body, isNew ? null : expected);
  return after(f, [file], `${isNew ? 'Add' : 'Edit'} agent ${agent} from the Neo projects page`);
}

async function deleteAgentNow({ project: name, name: agent } = {}) {
  const f = project(name);
  if (typeof agent !== 'string' || !AGENT.test(agent) || !exists(path.join(f.dir, `agents/${agent}.agent.md`))) fail(`没有 agent ${agent}`, 404);
  const users = dagFiles(f.dir, runJson(f.dir)).filter(d => parseGraph(readText(path.join(f.dir, d.file)) ?? '').nodes.some(n => n.agent === agent));
  if (users.length) fail(`${users.map(d => d.file).join('、')} 还在用 ${agent}，先从 DAG 里拿掉`);
  fs.rmSync(path.join(f.dir, `agents/${agent}.agent.md`));
  return after(f, [`agents/${agent}.agent.md`], `Remove agent ${agent} from the Neo projects page`);
}

function checked(value) {
  const body = text(value), errors = parseGraph(body).problems.filter(p => p.level === 'error');
  if (errors.length) fail(errors.map(p => `${p.line ? `第 ${p.line} 行：` : ''}${p.text}`).join('；'));
  return body;
}
async function saveDagNow({ project: name, file, text: value, version: expected } = {}) {
  const f = project(name);
  if (!dagFiles(f.dir, runJson(f.dir)).some(d => d.file === file)) fail(`没有 DAG 文件 ${file}`, 404);
  write(path.join(f.dir, file), checked(value), expected ?? null);
  return after(f, [file], `Edit DAG ${file} from the Neo projects page`);
}

function declaration(f) {
  const run = runJson(f.dir);
  if (!run.declared) fail('这个项目没有 project.run.json，只有 graph.mmd 这一个 DAG。要有多个具名 DAG，先给它加上 project.run.json');
  if (run.broken) fail('project.run.json 不是有效的 JSON，先修好它');
  return run;
}
const saveRun = (f, value, before) => write(path.join(f.dir, 'project.run.json'), JSON.stringify(value, null, 2) + '\n', version(before));

/** Adds a named DAG: a new graph-<name>.mmd, or an existing graph file that no name points to yet. */
async function addDagNow({ project: name, name: dag, file, text: value } = {}) {
  const f = project(name), run = declaration(f);
  if (typeof dag !== 'string' || !DAG_NAME.test(dag)) fail('DAG 名字用小写字母、数字和 -');
  const graphs = { ...(run.value.graphs ?? {}) };
  if (graphs[dag]) fail(`已经有叫 ${dag} 的 DAG`, 409);
  const target = file ?? `graph-${dag}.mmd`;
  if (!GRAPH_FILE.test(target)) fail('DAG 文件名要是 graph.mmd 或 graph-名字.mmd');
  const touched = ['project.run.json'];
  if (!exists(path.join(f.dir, target))) {
    write(path.join(f.dir, target), checked(value ?? `flowchart TD\n    start[agent:${agentNames(f.dir)[0] ?? 'main'}]\n`), null);
    touched.push(target);
  } else if (value !== undefined) fail(`${target} 已经存在；登记它时不要带内容，登记后再改`);
  graphs[dag] = target;
  saveRun(f, { ...run.value, graphs }, run.text);
  return after(f, touched, `Add DAG ${dag} from the Neo projects page`);
}

/** Removes a graph file and every name pointing to it. graph.mmd and the default stay. */
async function removeDagNow({ project: name, file } = {}) {
  const f = project(name);
  if (file === 'graph.mmd') fail('graph.mmd 是项目必须有的默认 DAG，不能删');
  const d = dagFiles(f.dir, runJson(f.dir)).find(x => x.file === file);
  if (!d) fail(`没有 DAG 文件 ${file}`, 404);
  if (d.default) fail('这是默认 DAG，先把默认换成别的');
  const touched = [];
  if (d.names.length) {
    const run = declaration(f), graphs = { ...run.value.graphs };
    for (const n of d.names) delete graphs[n];
    const value = { ...run.value, graphs };
    if (value.dagInputs) { value.dagInputs = { ...value.dagInputs }; for (const n of d.names) delete value.dagInputs[n]; }
    const sources = Object.entries(value.sources ?? {}).filter(([, s]) => d.names.includes(s?.dag)).map(([k]) => k);
    if (sources.length) fail(`source ${sources.join('、')} 还在用这个 DAG，先改 project.run.json 里的 sources`);
    saveRun(f, value, run.text); touched.push('project.run.json');
  }
  if (exists(path.join(f.dir, file)) && !dagFiles(f.dir, runJson(f.dir)).some(x => x.file === file && x.names.length)) {
    fs.rmSync(path.join(f.dir, file)); touched.push(file);
  }
  return after(f, touched, `Remove DAG ${file} from the Neo projects page`);
}

async function defaultDagNow({ project: name, name: dag } = {}) {
  const f = project(name), run = declaration(f);
  if (!run.value.graphs?.[dag]) fail(`没有叫 ${dag} 的 DAG`, 404);
  saveRun(f, { ...run.value, defaultDag: dag }, run.text);
  return after(f, ['project.run.json'], `Make ${dag} the default DAG from the Neo projects page`);
}
export const create = args => serial(() => createNow(args));
export const remove = args => serial(() => removeNow(args));
export const saveReadme = args => serial(() => saveReadmeNow(args));
export const saveAgent = args => serial(() => saveAgentNow(args));
export const deleteAgent = args => serial(() => deleteAgentNow(args));
export const saveDag = args => serial(() => saveDagNow(args));
export const addDag = args => serial(() => addDagNow(args));
export const removeDag = args => serial(() => removeDagNow(args));
export const defaultDag = args => serial(() => defaultDagNow(args));
