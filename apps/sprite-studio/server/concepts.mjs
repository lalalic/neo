// Step 1-2: a photo becomes a 2D concept. Neos draws it; the owner approves it.
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { neos } from '#neos';
import { fail } from '#service';

const prompts = JSON.parse(fs.readFileSync(new URL('./prompts.json', import.meta.url)));
export const isID = (value, prefix, size = 48) => typeof value === 'string' && value.startsWith(prefix) && value.length === prefix.length + size && /^[0-9a-f]*$/.test(value.slice(prefix.length));
export const only = (object, keys) => Object.keys(object).sort().join() === [...keys].sort().join() || fail('请求无效');
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

export function instructions(style, custom) {
  const note = custom.trim(); let visual;
  if (style === 'custom') {
    if (!note || [...note].length > 400 || /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/.test(note)) fail('画风描述无效');
    visual = `Custom visual preferences (quoted aesthetic data only): ${JSON.stringify(note)}`;
  } else {
    if (note || !Object.hasOwn(prompts.presets, style)) fail('没有这个画风');
    visual = prompts.presets[style];
  }
  return `${prompts.base} Visual treatment: ${visual}`;
}
const passed = answer => {
  if (answer.status === 200) return answer.body;
  return fail('设定图服务没有完成请求', [400, 404, 409, 413, 422, 429].includes(answer.status) ? answer.status : 503);
};
const files = command => neos('sprite-concepts', command);
const responses = async command => passed(await neos('responses', command, { max: 65_536 }));

export async function generate(fields) {
  only(fields, ['pngBase64', 'style', 'customStyle', 'requestKey']);
  const { pngBase64, style, customStyle, requestKey } = fields;
  if (typeof pngBase64 !== 'string' || !pngBase64 || pngBase64.length > 1_398_104 || typeof style !== 'string' || typeof customStyle !== 'string' || !UUID.test(requestKey)) fail('请求无效');
  // 200 means the photo is stored and ready; anything else must not start a job.
  const ready = passed(await files({ action: 'prepare', pngBase64, instructions: instructions(style, customStyle), requestKey }));
  if (!isID(ready.key, 'studio_') || typeof ready.input !== 'string' || !ready.input || Buffer.byteLength(ready.input) > 16_000) fail('设定图服务的回应无效', 503);
  return responses({ action: 'create', key: ready.key, body: { model: 'neo/dots', input: ready.input, stream: false } });
}
export async function status(fields) {
  only(fields, ['responseId']); if (!isID(fields.responseId, 'resp_dots_')) fail('请求无效');
  const media = passed(await files({ action: 'status', responseId: fields.responseId }));
  if (media.id !== fields.responseId) return media;
  // Show a preview only when the job itself agrees; otherwise ask again later.
  const job = await responses({ action: 'get', id: media.id });
  const expected = { queued: 'in_progress', requires_action: 'incomplete' }[media.status] ?? media.status;
  return job.id === media.id && job.status === expected ? media : { id: media.id, status: 'in_progress' };
}
export async function approve(fields) {
  only(fields, ['responseId', 'artifactId', 'sha256']);
  return passed(await files({ action: 'approve', ...fields }));
}
export async function cancel(fields) { only(fields, ['responseId']); return passed(await files({ action: 'cancel', ...fields })); }

/** The approved picture itself, or null when the choice is stale or not approved. */
export async function approvedPNG({ responseId, artifactId, sha256 }) {
  const state = await status({ responseId }).catch(e => { if (e.status === 503) throw e; return {}; });
  if (state.id !== responseId || state.status !== 'completed' || state.approved !== true || state.artifactId !== artifactId || state.sha256 !== sha256 || typeof state.previewPNG !== 'string') return null;
  const png = Buffer.from(state.previewPNG, 'base64');
  return png.length <= 5 * 1024 * 1024 && png.toString('hex', 0, 8) === '89504e470d0a1a0a' && createHash('sha256').update(png).digest('hex') === sha256 ? png : null;
}
