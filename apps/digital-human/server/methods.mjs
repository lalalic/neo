// The talking-head methods, their prices and which of them can run here.
import fs from 'node:fs';
import { privateFile } from './lab.mjs';

const shipped = JSON.parse(fs.readFileSync(new URL('./methods.json', import.meta.url))).methods;
/** An engine the owner installed on the paired node: only a fixed name, never a command. */
export const ownerEngine = m => m.provider === 'worknode-personal' && m.family === 'lip_sync' && m.free && !m.argv
  && JSON.stringify(m.needs) === '["video","voice"]' && /^personal-[a-z0-9-]{1,48}$/.test(m.id) ? m.id : null;
export const onNode = m => Boolean(m) && ((['gnm-v4-worknode', 'gnm-maya-worknode'].includes(m.id) && m.provider === 'worknode' && m.family === 'lip_sync') || ownerEngine(m) !== null);
export const runnable = m => onNode(m) || m.argv?.length > 0;

function owned(folder) {
  const text = privateFile(`${folder}/owner-methods.json`, 65_536), seen = new Set();
  try {
    return JSON.parse(text).methods.filter(m => ownerEngine(m) && m.name && m.name.length <= 100 && m.max_voice_s > 0 && m.max_voice_s <= 120 && !seen.has(m.id) && seen.add(m.id));
  } catch { return []; }
}
export const loadMethods = folder => [...shipped, ...owned(folder)];

const thousandth = usd => Math.round(usd * 1000) / 1000;
/** Estimated USD for this much voice and reference video. */
export function estimate(m, voiceS, videoS) {
  if (m.free) return 0;
  const seconds = m.id === 'happywan-r2v' ? Math.max(2, Math.ceil(voiceS ?? 0)) : voiceS ?? 0;
  let usd = m.usd_per_output_second * seconds;
  if (m.usd_per_input_video_second && videoS) usd += m.usd_per_input_video_second * Math.min(videoS, m.input_video_billed_max_s ?? videoS);
  return thousandth(usd);
}
