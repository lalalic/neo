// What is known about a job after a crash, a restart or a lost answer.
// Unknown stays unknown: nothing here may lead to a second paid submission.
import fs from 'node:fs';
import { privateFile, RUN_ID } from './lab.mjs';

const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
const json = text => { try { return JSON.parse(text); } catch { return null; } };

/** The local supervisor's own receipt for exactly this attempt. */
export function attempt(folder, token) {
  if (!UUID.test(token ?? '')) return null;
  const value = json(privateFile(`${folder}/attempt-${token}.json`, 4096));
  return value?.token === token ? value : null;
}
export const nodeReceipt = (folder, id) => privateFile(`${folder}/worknode-attempt`, 64) === id;

/** A provider task that was accepted and can still be asked for its result. */
export function openTask(folder, method) {
  const provider = { 'happywan-r2v': 'happywan', 'infinitetalk-kaggle': 'kaggle', 'videoretalk-bailian': 'videoretalk' }[method];
  const task = provider && json(privateFile(`${folder}/${provider}-receipt.json`, 4096));
  if (!task) return null;
  if (provider === 'kaggle') {
    return task.version === 1 && /^[a-z0-9][a-z0-9_-]{0,63}\/neo-dh-[a-f0-9]{18}$/.test(task.kernel)
      && ['submitted', 'queued', 'running', 'complete', 'cancel_requested', 'new_script'].includes(task.state) ? provider : null;
  }
  return UUID.test(task.task_id ?? '') && ['submitted', 'PENDING', 'RUNNING', 'SUCCEEDED'].includes(task.state) ? provider : null;
}
/** `absent`: nothing was submitted. `terminal`: the provider ended the task
 *  (it may still charge). Anything unreadable is `uncertain`. */
export function retalkState(folder, id) {
  if (!RUN_ID.test(id)) return 'uncertain';
  try { const info = fs.lstatSync(folder); if (!info.isDirectory() || info.uid !== process.getuid() || info.mode & 0o077) return 'uncertain'; } catch { return 'uncertain'; }
  const file = `${folder}/videoretalk-receipt.json`;
  try { fs.lstatSync(file); } catch (e) { return e.code === 'ENOENT' ? 'absent' : 'uncertain'; }
  const task = json(privateFile(file, 4096));
  return UUID.test(task?.task_id ?? '') && ['FAILED', 'CANCELED'].includes(task.state) ? 'terminal' : 'uncertain';
}
export function normalizedInput(folder) {
  const r = json(privateFile(`${folder}/normalized/receipt.json`, 8192));
  if (r?.profile !== 'playground-h264-720p25-mp3-mono16k48-v1') return undefined;
  const out = { width: r.video?.width, height: r.video?.height, frames: r.video?.frames, fps: 25, video_bytes: r.video?.bytes, voice_bytes: r.voice?.bytes, original_video_bytes: r.originals?.video?.bytes, original_voice_bytes: r.originals?.voice?.bytes };
  return Object.values(out).every(n => Number.isInteger(n) && n > 0) ? { ...out, video_codec: 'H.264', voice_codec: 'MP3' } : undefined;
}
