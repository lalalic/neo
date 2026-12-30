// One drawing request: checks what the page sends and what Neos returns.
import { createHash } from 'node:crypto';
import { neos } from '#neos';
import { fail } from '#service';
import { catalog } from './atlas.mjs';

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/, SHA = /^[0-9a-f]{64}$/;
const exactly = (object, keys) => Object.keys(object).sort().join() === [...keys].sort().join();

/** A complete PNG with nothing after its end, within the size limits. */
export function validPNG(base64, max, side) {
  if (typeof base64 !== 'string' || base64.length > Math.ceil(max / 3) * 4 || !/^[A-Za-z0-9+/]+={0,2}$/.test(base64)) return null;
  const data = Buffer.from(base64, 'base64');
  if (data.length < 45 || data.length > max || data.toString('hex', 0, 8) !== '89504e470d0a1a0a' || data.toString('latin1', 12, 16) !== 'IHDR') return null;
  if ([data.readUInt32BE(16), data.readUInt32BE(20)].some(n => n < 1 || n > side)) return null;
  for (let at = 8; at + 12 <= data.length;) {
    const next = at + 12 + data.readUInt32BE(at);
    if (data.toString('latin1', at + 4, at + 8) === 'IEND') return next === data.length ? data : null;
    at = next;
  }
  return null;
}
function check(action, fields) {
  const bad = () => fail('图片、描述或生成结果无效');
  if (!UUID.test(fields.key)) bad();
  if (action !== 'generate') return exactly(fields, ['key']) || bad();
  if (!exactly(fields, ['key', 'style', 'prompt', 'png']) || !Number.isInteger(fields.style) || fields.style < 1 || fields.style > 32) bad();
  if (typeof fields.prompt !== 'string' || !fields.prompt.trim() || Buffer.byteLength(fields.prompt) > 6000) bad();
  if (fields.png !== null && !validPNG(fields.png, 1_048_576, 1024)) bad();
  catalog();
}
export async function drawing(action, fields) {
  check(action, fields);
  const { status, body } = await neos('style-workshop', { ...fields, action });
  if (![200, 202].includes(status)) fail('图像服务未能完成请求', [404, 409, 413, 422, 429].includes(status) ? status : 503);
  const done = body.status === 'completed', known = action === 'result' ? ['key', 'status', 'sha256', 'code', 'png'] : ['key', 'status', 'sha256', 'code'];
  const valid = body.key === fields.key && ['submitted', 'working', 'completed', 'failed'].includes(body.status) && Object.keys(body).every(k => known.includes(k))
    && (done ? SHA.test(body.sha256) : body.sha256 === undefined && body.png === undefined);
  if (!valid) fail('图像服务的回应无效');
  if (done && action === 'result') {
    const data = validPNG(body.png, 5_242_880, 2048);
    if (!data || createHash('sha256').update(data).digest('hex') !== body.sha256) fail('图片校验失败');
  }
  return body;
}
