// The page's CSP allows no outside images, so the service fetches the ones our data names.
// Only these hosts, only images, only a few MB; kept in memory, nothing written to disk.
import { fail } from '#service';

const HOSTS = new Set(['cbu01.alicdn.com', 'ywgimg.yiwugo.com', 's.500fd.com']);
const LIMIT = 3_000_000;
const cache = new Map();

export const allowedImage = url => { try { const u = new URL(url); return u.protocol === 'https:' && HOSTS.has(u.hostname) && !u.port; } catch { return false; } };

export async function image(url) {
  if (!allowedImage(url)) fail('不支持这个图片来源');
  if (!cache.has(url)) {
    const r = await fetch(url, { redirect: 'error', signal: AbortSignal.timeout(10_000) }).catch(() => fail('图片拿不到'));
    const type = r.headers.get('content-type')?.split(';')[0] ?? '';
    if (!r.ok || !/^image\/(jpeg|png|webp|gif)$/.test(type) || Number(r.headers.get('content-length')) > LIMIT) fail('图片拿不到');
    const bytes = Buffer.from(await r.arrayBuffer());
    if (bytes.length > LIMIT) fail('图片太大');
    if (cache.size > 60) cache.clear();
    cache.set(url, `data:${type};base64,${bytes.toString('base64')}`);
  }
  return { data: cache.get(url) };
}
