// Checks files on this Mac. A file name is no evidence: ffprobe reads the streams.
import { execFile } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { promisify } from 'node:util';
import { fail } from '#service';

const run = promisify(execFile), hundredth = s => Math.round(s * 100) / 100;
const KINDS = { mp4: 'video', mov: 'video', m4v: 'video', webm: 'video', wav: 'voice', mp3: 'voice', m4a: 'voice', aac: 'voice', flac: 'voice', png: 'image', jpg: 'image', jpeg: 'image', webp: 'image', glb: 'model' };
const MAX_MODEL = 24 * 1024 * 1024;
export const PATH = [`${process.env.HOME}/.local/bin`, `${process.env.HOME}/.cargo/bin`, `${process.env.HOME}/.neo/bin`, '/opt/homebrew/bin', '/usr/local/bin', '/usr/bin', '/bin', process.env.PATH ?? ''].join(':');

function validModel(file) {
  try {
    const size = fs.statSync(file).size; if (size < 28 || size > MAX_MODEL) return false;
    const glb = fs.readFileSync(file), length = glb.readUInt32LE(12);
    if (glb.toString('latin1', 0, 4) !== 'glTF' || glb.readUInt32LE(4) !== 2 || glb.readUInt32LE(8) !== size || glb.toString('latin1', 16, 20) !== 'JSON' || 20 + length > size) return false;
    const scene = JSON.parse(glb.toString('utf8', 20, 20 + length));
    return scene.asset?.version?.startsWith('2') && scene.meshes?.some(m => m.primitives?.some(p => Number.isInteger(p.attributes?.POSITION)))
      && !(scene.buffers ?? []).some(b => b.uri) && !(scene.images ?? []).some(i => i.uri);
  } catch { return false; }
}
export function checkedMedia(given, kind) {
  const expanded = given.replace(/^~(?=\/)/, process.env.HOME);
  if (!path.isAbsolute(expanded)) fail('要用这台 Mac 上的完整路径');
  let file; try { file = fs.realpathSync(expanded); } catch { fail(`找不到文件 ${expanded}`); }
  if (!fs.statSync(file).isFile()) fail(`找不到文件 ${file}`);
  const found = KINDS[path.extname(file).slice(1).toLowerCase()] ?? fail('只支持视频、音频、图片和 GLB 3D 模型');
  if (kind && kind !== found) fail(`这个文件是${found}，不是${kind}`);
  if (found === 'model' && !validModel(file)) fail('无效或不支持的 GLB 模型（最大 24 MiB）');
  return { file, kind: found };
}
async function probe(file) {
  const { stdout } = await run('ffprobe', ['-v', 'error', '-protocol_whitelist', 'file', '-show_entries', 'format=duration:stream=codec_type,duration,width,height', '-of', 'json', file], { env: { ...process.env, PATH }, timeout: 30_000, maxBuffer: 1 << 20 });
  const { format = {}, streams = [] } = JSON.parse(stdout);
  return { duration: Number(format.duration), of: type => streams.find(s => s.codec_type === type) };
}
export async function duration(file) {
  const d = await probe(file).then(p => p.duration, () => NaN);
  return d > 0 && Number.isFinite(d) ? hundredth(d) : undefined;
}
export const isPicture = file => probe(file).then(p => p.of('video')?.width > 0, () => false);
/** The verified length. With both wanted, neither stream may end early. */
export async function inspect(file, { video = false, audio = false }) {
  const info = await probe(file).catch(() => fail('素材或成品不是有效文件'));
  const v = info.of('video'), a = info.of('audio');
  if (!(info.duration > 0) || !Number.isFinite(info.duration) || (video && !v) || (audio && !a)) fail('缺少有效时长、视频轨或音频轨');
  if (video && audio && ![v, a].every(s => Number(s.duration) >= info.duration - 0.25)) fail('成品音轨或视频轨不完整');
  return hundredth(info.duration);
}
