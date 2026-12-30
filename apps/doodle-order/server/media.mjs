// Art from the artist (in pieces) and finished videos from this Mac.
import fs from 'node:fs';
import path from 'node:path';
import { episodeIn, newID } from './db.mjs';
import { fail } from './errors.mjs';
import { artistOrder } from './orders.mjs';

export const MAX_FILE = 500 * 1024 * 1024, MAX_PIECE = 4 * 1024 * 1024;
const TYPES = { 'image/png': 'png', 'image/jpeg': 'jpg', 'video/mp4': 'mp4', 'video/quicktime': 'mov' };
const folder = (db, id) => path.join(db.dir, 'media', id);

function matches(data, ext) {
  if (ext === 'png') return data.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10]));
  if (ext === 'jpg') return data.subarray(0, 3).equals(Buffer.from([0xff, 0xd8, 0xff]));
  return data.subarray(4, 8).toString('latin1') === 'ftyp';
}

/** One piece of a file; pieces arrive in order. Returns the art once complete. */
export function receiveArt(db, { order, upload, offset, total, type }, data) {
  const episode = artistOrder(db.state, order), ext = Object.hasOwn(TYPES, type) ? TYPES[type] : null;
  if (!ext || !/^[0-9a-f]{32}$/.test(upload)) fail('只收 PNG、JPG、MP4、MOV');
  if (![offset, total].every(Number.isSafeInteger) || offset < 0 || total > MAX_FILE || !data.length || data.length > MAX_PIECE || offset + data.length > total) fail('文件太大或不完整');
  if (episode.art.length >= 12) fail('每张订单最多 12 个文件');
  const dir = folder(db, order), part = path.join(dir, `part-${upload}`);
  if (offset === 0) {
    if (!matches(data, ext)) fail('文件内容和类型不一致');
    fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
    // One unfinished file per order: a new one replaces what was abandoned.
    for (const f of fs.readdirSync(dir)) if (f.startsWith('part-')) fs.rmSync(path.join(dir, f));
    fs.writeFileSync(part, data, { flag: 'wx', mode: 0o600 });
  } else {
    if (!fs.existsSync(part) || fs.statSync(part).size !== offset) fail('上传中断了，请重新选文件');
    fs.appendFileSync(part, data);
  }
  if (offset + data.length < total) return null;
  const art = { id: newID('a'), file: `${newID('art-')}.${ext}`, kind: type.split('/')[0] };
  fs.renameSync(part, path.join(dir, art.file));
  db.commit(s => { episodeIn(s, order).art.push(art); });
  return art;
}
export function removeArt(db, id, artID) {
  const art = artistOrder(db.state, id).art.find(a => a.id === artID) ?? fail('找不到这张画');
  db.commit(s => { const e = episodeIn(s, id); e.art = e.art.filter(a => a.id !== artID); });
  fs.rmSync(path.join(folder(db, id), art.file), { force: true });
}
export async function importVideo(db, id, source) {
  const ext = path.extname(source).toLowerCase();
  if (!path.isAbsolute(source) || !['.mp4', '.mov'].includes(ext) || !fs.statSync(source, { throwIfNoEntry: false })?.isFile()) fail('需要这台 Mac 上的 mp4 或 mov 文件（完整路径）');
  const name = newID('video-') + ext;
  await fs.promises.mkdir(folder(db, id), { recursive: true, mode: 0o700 });
  await fs.promises.copyFile(source, path.join(folder(db, id), name));
  return name;
}
export const videoPath = (db, id, file) => path.join(folder(db, id), file);

/** `<episode>/<file id>` as a path under the data folder. The artist reaches only her own art. */
export function mediaFile(db, ref, artist) {
  const [id, item, ...rest] = ref.split('/'), e = db.state.episodes.find(x => x.id === id);
  if (!e || rest.length || (artist && e.status === 'draft')) return null;
  const file = e.art.find(a => a.id === item)?.file ?? (artist ? null : e.videos.find(v => v.id === item)?.file);
  return file ? `media/${e.id}/${file}` : null;
}
