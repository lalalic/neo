// Step 3: the approved concept becomes a 3D character. The local 3D worker
// (worker/worker.py) does the work; this file asks it and checks its answers.
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { dataFolder, fail, FileReply, native, neoHome } from '#service';
import { approvedPNG, isID, only } from './concepts.mjs';

const MODEL = 'Hyper3D Rodin Gen-2.5', MAX_GLB = 24 * 1024 * 1024;
function worker() {
  const root = process.env.NEO_STUDIO_WORKER || `${neoHome()}/data/app/sprite-studio-gnm`, file = `${root}/endpoint.json`;
  try {
    const info = fs.lstatSync(file), folder = fs.lstatSync(root), end = JSON.parse(fs.readFileSync(file));
    if (info.isFile() && folder.isDirectory() && !((info.mode | folder.mode) & 0o077) && end.version === 1 && end.port > 1024 && isID(end.key, '', 64)) return end;
  } catch {}
  return fail('本机 3D 生成服务暂不可用', 503);
}
async function ask(action, body, headers = { 'content-type': 'application/json' }) {
  const { port, key } = worker();
  const response = await fetch(`http://127.0.0.1:${port}/fit/${action}`, { method: 'POST', redirect: 'error', headers: { 'x-neo-studio-worker': key, ...headers }, body, signal: AbortSignal.timeout(action === 'mesh' ? 30_000 : 10_000) })
    .catch(() => fail('本机 3D 生成服务暂不可用', 503));
  if (![200, 202].includes(response.status)) fail('3D 形象没能完成', [400, 404, 409, 413, 429].includes(response.status) ? response.status : 503);
  return response;
}
const jobOf = fields => { if (!isID(fields.jobId, '') || !isID(fields.sha256, '', 64)) fail('请求无效'); return JSON.stringify({ jobId: fields.jobId, sha256: fields.sha256 }); };
const selectionOf = fields => { if (!isID(fields.responseId, 'resp_dots_') || !isID(fields.artifactId, 'spv_') || !isID(fields.sha256, '', 64)) fail('请求无效'); return fields; };

export async function start(fields) {
  only(fields, ['responseId', 'artifactId', 'sha256']); selectionOf(fields);
  const png = await approvedPNG(fields) ?? fail('这张设定图没有选定或已过期', 409);
  return (await ask('start', png, { 'content-type': 'image/png', 'x-neo-approved-response': fields.responseId, 'x-neo-approved-artifact': fields.artifactId, 'x-neo-approved-png': fields.sha256 })).json();
}
export async function status(fields) { only(fields, ['jobId', 'sha256']); return (await ask('status', jobOf(fields))).json(); }
export async function cancel(fields) { only(fields, ['jobId', 'sha256']); return (await ask('cancel', jobOf(fields))).json(); }

const folder = () => { const path = `${dataFolder()}/models`; fs.mkdirSync(path, { recursive: true, mode: 0o700 }); return path; };
async function save(fields) {
  const response = await ask('mesh', jobOf(fields)), glb = Buffer.from(await response.arrayBuffer());
  if (response.headers.get('content-type') !== 'model/gltf-binary' || glb.length > MAX_GLB || glb.toString('latin1', 0, 4) !== 'glTF') fail('3D 模型无效', 503);
  const sha256 = createHash('sha256').update(glb).digest('hex'), path = `${folder()}/${sha256}.glb`;
  if (!fs.existsSync(path)) { fs.writeFileSync(`${path}.new`, glb, { mode: 0o600 }); fs.renameSync(`${path}.new`, path); }
  // The desktop keeps its own copy; here a few recent models are enough.
  const old = fs.readdirSync(folder()).filter(n => n.endsWith('.glb')).map(n => ({ n, at: fs.statSync(`${folder()}/${n}`).mtimeMs })).sort((a, b) => b.at - a.at).slice(8);
  for (const { n } of old) fs.rmSync(`${folder()}/${n}`, { force: true });
  return { sha256, path };
}
export async function mesh(fields) { only(fields, ['jobId', 'sha256']); return new FileReply((await save(fields)).path); }

// The desktop Sprite. Neo.app parses the model again before it shows it.
const desktop = (operation, input) => native('desktop-sprite', operation, input);
export const appearance = {
  status: () => desktop('status'),
  revert: fields => { only(fields, ['expectedRevision', 'requestId']); return desktop('revert', fields); },
  async apply(fields) {
    only(fields, ['expectedRevision', 'requestId', 'responseId', 'artifactId', 'sha256', 'jobId', 'meshSHA256']);
    selectionOf(fields); if (!isID(fields.meshSHA256, '', 64)) fail('请求无效');
    const commitment = [fields.responseId, fields.artifactId, fields.sha256, fields.jobId, fields.meshSHA256].join(':');
    const change = { expectedRevision: fields.expectedRevision, requestId: fields.requestId, commitment, sha256: fields.meshSHA256 };
    // A repeated click after a lost answer returns the first result.
    const before = await desktop('fulfilled', change);
    if (before.done) return before.state;
    const stale = () => fail('这版模型已更新', 409), job = { jobId: fields.jobId, sha256: fields.sha256 };
    const current = async () => { const s = await status(job); return s.status === 'ready' && s.model === MODEL && s.format === 'glb' && s.responseId === fields.responseId && s.artifactId === fields.artifactId && s.sha256 === fields.sha256 && s.meshSHA256 === fields.meshSHA256 ? s : stale(); };
    if (!await approvedPNG(fields)) stale();
    await current();
    const model = await save(job);
    if (model.sha256 !== fields.meshSHA256) stale();
    // Checked again, so a preview cancelled meanwhile is not applied.
    const { vertices, triangles } = await current();
    return desktop('apply', { ...change, file: `models/${model.sha256}.glb`, vertices, triangles });
  },
};
