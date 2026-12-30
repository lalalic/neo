// Runs a method on the owner's paired node. Only the chosen media and the
// shipped engine are sent there, over the private node link Neo.app keeps.
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { fail, native, neoHome } from '#service';
import { privateFile, RUN_ID } from './lab.mjs';
import { PATH } from './media.mjs';

const PIECE = 196_608, MAX_IN = 128 * 1024 * 1024, MAX_OUT = 256 * 1024 * 1024;
const RUNNERS = new URL('./runners/', import.meta.url).pathname;
const quote = text => `'${text.replaceAll("'", `'\\''`)}'`;
const sleep = ms => new Promise(done => setTimeout(done, ms));
const alive = signal => { if (signal?.aborted) throw new Stopped(); };
/** The node said the job itself failed; asking again cannot help. */
export class NodeFailure extends Error {}
class Stopped extends Error {}

const ask = async command => JSON.parse(JSON.parse((await native('paired-node', 'invoke', { command }, 120_000)).answer).result);
async function shell(command) {
  const { exitCode, stdout, stderr } = await ask(`exec -- run -- ${command}`);
  if (exitCode !== 0) throw Error(`Worknode command failed: ${String(stderr).slice(-500)}`);
  return stdout;
}
async function upload(file, to, signal) {
  const fd = fs.openSync(file, 'r'), hash = createHash('sha256'), piece = Buffer.alloc(PIECE); let total = 0;
  try {
    for (let n; (n = fs.readSync(fd, piece, 0, PIECE, null)) > 0;) {
      alive(signal);
      const data = piece.subarray(0, n), text = data.toString('base64');
      if ((total += n) > MAX_IN) fail('素材超过128 MiB限制');
      hash.update(data);
      const receipt = await ask(`fs -- ${total === n ? 'write' : 'append'} ${quote(`${to}.b64`)} -- ${text}`);
      if (receipt.bytesWritten !== text.length) throw Error('Worknode transfer receipt incomplete');
    }
  } finally { fs.closeSync(fd); }
  if (!total) fail('素材文件为空');
  const sha256 = hash.digest('hex');
  const there = await shell(`umask 077; /usr/bin/base64 -D -i ${quote(`${to}.b64`)} -o ${quote(to)} && /usr/bin/shasum -a 256 ${quote(to)}`);
  if (there.split(' ')[0] !== sha256) fail('Worknode素材校验失败');
  await shell(`rm -f ${quote(`${to}.b64`)}`);
  return sha256;
}
async function download(from, output, signal) {
  const [size, expected] = (await shell(`wc -c < ${quote(from)}; /usr/bin/shasum -a 256 ${quote(from)}`)).trim().split(/\s+/);
  if (!(size > 0) || size > MAX_OUT) throw Error('Worknode output size invalid');
  const partial = `${output}.partial`, fd = fs.openSync(partial, 'w', 0o600), hash = createHash('sha256');
  try {
    for (let at = 0; at < size; at += PIECE) {
      alive(signal);
      const data = Buffer.from(await shell(`/bin/dd if=${quote(from)} bs=${PIECE} skip=${at / PIECE} count=1 2>/dev/null | /usr/bin/base64`), 'base64');
      if (data.length !== Math.min(PIECE, size - at)) throw Error('Worknode output transfer incomplete');
      fs.writeSync(fd, data); hash.update(data);
    }
    if (hash.digest('hex') !== expected) throw Error('Worknode output checksum mismatch');
    fs.closeSync(fd); fs.renameSync(partial, output);
  } catch (e) { try { fs.closeSync(fd); } catch {} fs.rmSync(partial, { force: true }); throw e; }
}

function local(command, args, log, timeout, label, signal) {
  return new Promise((done, reject) => execFile(command, args, { env: { ...process.env, PATH, PYTHONDONTWRITEBYTECODE: '1' }, timeout, signal, maxBuffer: 1 << 24 }, (error, stdout, stderr) => {
    fs.writeFileSync(log, stdout + stderr, { mode: 0o600 });
    if (signal?.aborted) reject(new Stopped()); else if (error) reject(Error(error.killed ? `${label}超时` : `${label}失败，请查运行日志`)); else done();
  }));
}
/** The same private H.264 and MP3 pair that every cloud method gets. */
async function normalize(video, voice, folder, signal) {
  await local('python3', [`${RUNNERS}neo_dh_media.py`, video, voice, folder], `${folder}/normalization.log`, 900_000, '素材标准化', signal);
  let receipt; try { receipt = JSON.parse(privateFile(`${folder}/normalized/receipt.json`, 8192)); } catch {}
  const pair = { video: `${folder}/normalized/video.mp4`, voice: `${folder}/normalized/voice.mp3` };
  const good = key => { const i = fs.lstatSync(pair[key]); return i.isFile() && i.size === receipt[key].bytes && i.size <= MAX_IN && /^[0-9a-f]{64}$/.test(receipt[key].sha256); };
  if (receipt?.profile !== 'playground-h264-720p25-mp3-mono16k48-v1' || !good('video') || !good('voice')) fail('素材标准化回执不匹配');
  return { ...pair, sha256: { video: receipt.video.sha256, voice: receipt.voice.sha256 } };
}
async function mayaCues(voice, folder, signal) {
  const tool = `${neoHome()}/data/app/digital-human/gnm-maya-tools/Rhubarb-Lip-Sync-1.14.0-macOS/rhubarb`;
  try { fs.accessSync(tool, fs.constants.X_OK); } catch { fail('GNM-Maya Rhubarb 1.14 尚未安装'); }
  const wav = `${folder}/rhubarb-voice.wav`, cues = `${folder}/cues.json`;
  await local('ffmpeg', ['-nostdin', '-loglevel', 'error', '-y', '-i', voice, '-ar', '16000', '-ac', '1', '-c:a', 'pcm_s16le', wav], `${folder}/rhubarb-ffmpeg.log`, 60_000, '口型分析', signal);
  await local(tool, ['-r', 'phonetic', '--threads', '1', '-f', 'json', '-o', cues, wav], `${folder}/rhubarb.log`, 150_000, '口型分析', signal);
  return cues;
}
async function base() {
  const home = (await shell(`printf '%s' "$HOME"`)).trim();
  if (!home.startsWith('/') || home.includes('\n')) throw Error('Worknode home invalid');
  return `${home}/.neo/data/app/digital-human`;
}

async function result(remote, output, signal) {
  const deadline = Date.now() + 1_020_000; let errors = 0;
  while (Date.now() < deadline) {
    try {
      alive(signal);
      const state = (await shell(`test -d ${quote(remote)} || exit 1; if test -f ${quote(`${remote}/status`)}; then cat ${quote(`${remote}/status`)}; else printf pending; fi`)).trim();
      if (state === '0') { await download(`${remote}/result.mp4`, output, signal); return await shell(`cat ${quote(`${remote}/result.json`)}`).catch(() => 'Worknode result checksum verified'); }
      if (state !== 'pending') throw new NodeFailure(`Worknode task failed: ${(await shell(`tail -n 6 ${quote(`${remote}/run.log`)}`).catch(() => `exit ${state}`)).slice(-700)}`);
      errors = 0; await sleep(2000);
    } catch (e) {
      if (e instanceof NodeFailure || e instanceof Stopped) throw e;
      // The remote result stays; a later resume can ask for the same job.
      if (++errors >= 8) throw Error('Worknode 连接或下载中断；可恢复取回原任务，不会重新运行。');
      await sleep(3000);
    }
  }
  throw Error('Worknode 暂未返回结束回执；可恢复查询原任务。');
}
async function observe(remote, output, signal) {
  try { return await result(remote, output, signal); } catch (e) {
    if (signal?.aborted) await shell(`touch ${quote(`${remote}/cancel`)}`).catch(() => {});
    throw e;
  }
}
/** Asks again for exactly this job; never uploads or starts anything. */
export async function resumeOnNode(id, output, signal) {
  if (!RUN_ID.test(id)) fail('Invalid run id');
  return observe(`${await base()}/gnm-runs/${id}`, output, signal);
}
export async function runOnNode({ id, folder, video, voice, output, maya, engine, signal }) {
  if (!RUN_ID.test(id) || (engine && !/^personal-[a-z0-9-]{1,48}$/.test(engine))) fail('Invalid run id');
  const media = await normalize(video, voice, folder, signal), cues = maya ? await mayaCues(media.voice, folder, signal) : null;
  const root = await base(), runtime = `${root}/gnm-runtime-v1`, remote = `${root}/gnm-runs/${id}`;
  if (engine) await shell(`test -f ${quote(`${runtime}/owner-engines/${engine}/run.py`)}`);
  await shell(`umask 077; test -f ${quote(`${runtime}/ready`)} && mkdir -p ${quote(`${root}/gnm-runs`)} && mkdir ${quote(remote)}`);
  if (await upload(media.video, `${remote}/video.mp4`, signal) !== media.sha256.video || await upload(media.voice, `${remote}/voice.mp3`, signal) !== media.sha256.voice) fail('标准化素材传输后的校验不匹配');
  await upload(`${RUNNERS}neo-dh-gnm-composite.py`, `${remote}/engine.py`, signal);
  await upload(`${RUNNERS}neo-dh-gnm-job.py`, `${remote}/job.py`, signal);
  if (cues) await upload(cues, `${remote}/cues.json`, signal);
  alive(signal);
  const mode = engine ? ` personal ${quote(engine)}` : maya ? ' maya' : '';
  // Written before the launch: from here on the job may exist, so it is only asked for.
  fs.writeFileSync(`${folder}/worknode-attempt`, id, { mode: 0o600 });
  await shell(`set -e; cd ${quote(remote)}; umask 077; nohup ${quote(`${runtime}/venv/bin/python`)} job.py ${quote(runtime)} 'video.mp4' 'voice.mp3'${mode} > supervisor.log 2>&1 </dev/null &`).catch(() => {});
  return observe(remote, output, signal);
}
