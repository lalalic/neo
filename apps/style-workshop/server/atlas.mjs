// The pinned FrameAtlas collection, cached privately on this Mac by
// scripts/install-atlas.py. Only the checked catalog and its pictures are served.
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { fail, neoHome } from '#service';

const SOURCE = 'https://github.com/lhlGitHub/frame-atlas', REVISION = 'fbaf6a9cb6c64d39ffa0eb869817445d5b25f379';
const IDS = [...Array(13).keys()].map(n => 101 + n).concat([...Array(19).keys()].map(n => 201 + n));
const root = () => process.env.NEO_STYLE_ATLAS || `${neoHome()}/data/app/style-workshop-atlas`;
const text = (value, max) => typeof value === 'string' && value.length > 0 && Buffer.byteLength(value) <= max;

function bytes(name, max) {
  const folder = fs.lstatSync(root()), file = `${root()}/${name}`, info = fs.lstatSync(file);
  if (!folder.isDirectory() || !info.isFile() || (folder.mode | info.mode) & 0o077 || info.uid !== process.getuid() || !info.size || info.size > max) throw Error(name);
  return fs.readFileSync(file);
}
export function catalog() {
  try {
    const c = JSON.parse(bytes('catalog.json', 160_000));
    const good = c.source === SOURCE && c.revision === REVISION && c.styles.length === 32 && c.styles.every((look, i) =>
      look.id === i + 1 && look.sourceID === String(IDS[i]) && text(look.name, 400) && text(look.group, 400) && text(look.recipe, 2000)
      && [1, 2].includes(look.images.length) && look.scenes.length === look.images.length && look.scenes.every(s => text(s, 3500))
      && look.images.every((image, j) => image.name === `${i + 1}-${j + 1}.webp` && /^[0-9a-f]{64}$/.test(image.sha256)));
    if (good && c.styles.flatMap(s => s.images).length === 33) return c;
  } catch {}
  return fail('FrameAtlas 私有图鉴未安装或不可读', 503);
}
export function picture(name) {
  const entry = catalog().styles.flatMap(s => s.images).find(image => image.name === name);
  if (!entry) return null;
  try {
    const data = bytes(name, 262_144);
    if (data.toString('latin1', 0, 4) === 'RIFF' && data.toString('latin1', 8, 12) === 'WEBP'
      && createHash('sha256').update(data).digest('hex') === entry.sha256) return `${root()}/${name}`;
  } catch {}
  return fail('图鉴图片校验失败', 503);
}
