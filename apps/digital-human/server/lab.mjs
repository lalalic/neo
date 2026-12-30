// The lab's record: sources and runs in lab.json, one private folder per run.
import { randomBytes } from 'node:crypto';
import fs from 'node:fs';
import { fail } from '#service';

/** A small regular file that only the owner can read, or null. */
export function privateFile(path, max) {
  try {
    const info = fs.lstatSync(path);
    return info.isFile() && !(info.mode & 0o077) && info.uid === process.getuid() && info.size > 0 && info.size <= max ? fs.readFileSync(path, 'utf8') : null;
  } catch { return null; }
}
export const now = () => new Date().toISOString().replace(/\.\d+Z$/, 'Z');
export const RUN_ID = /^r-\d{4}-\d{6}-[0-9a-f]{4}$/;
export function newID(prefix) {
  const d = new Date(), two = n => String(n).padStart(2, '0');
  return `${prefix}-${two(d.getMonth() + 1)}${two(d.getDate())}-${two(d.getHours())}${two(d.getMinutes())}${two(d.getSeconds())}-${randomBytes(2).toString('hex')}`;
}
const sorted = value => Array.isArray(value) ? value.map(sorted) : value && typeof value === 'object'
  ? Object.fromEntries(Object.keys(value).sort().filter(k => value[k] !== undefined && value[k] !== null).map(k => [k, sorted(value[k])])) : value;

export class Lab {
  constructor(folder) {
    this.folder = folder; this.file = `${folder}/lab.json`; this.problem = null;
    fs.mkdirSync(folder, { recursive: true, mode: 0o700 });
    this.record = { version: 1, sources: [], runs: [] };
    if (!fs.existsSync(this.file)) return;
    try {
      const saved = JSON.parse(fs.readFileSync(this.file, 'utf8'));
      if (!Array.isArray(saved.sources) || !Array.isArray(saved.runs)) throw Error('shape');
      for (const run of saved.runs) run.ratings ??= {};
      this.record = saved;
    } catch { this.problem = '运行记录无法读取；为避免重复生成已禁止修改，请先恢复记录文件。'; }
  }
  get sources() { return this.record.sources; }
  get runs() { return this.record.runs; }
  source(id) { return this.sources.find(s => s.id === id); }
  run(id) { return this.runs.find(r => r.id === id); }
  runFolder(id) { return `${this.folder}/runs/${id}`; }
  requireWritable() { if (this.problem) fail(this.problem); }
  persist() {
    this.requireWritable();
    const temp = `${this.file}.new`, fd = fs.openSync(temp, 'w', 0o600);
    try { fs.writeFileSync(fd, JSON.stringify(sorted(this.record), null, 2)); fs.fsyncSync(fd); } finally { fs.closeSync(fd); }
    fs.renameSync(temp, this.file);
  }
  save() { try { this.persist(); } catch (e) { console.error(e); this.problem ??= '运行记录无法保存；为避免重复生成已禁止修改，请先检查存储。'; } }
  /** Applies a change only when it is safely on disk. */
  change(edit) {
    this.requireWritable();
    const before = structuredClone(this.record);
    try { edit(this.record); this.persist(); } catch (e) { this.record = before; throw e; }
  }
  update(id, fields) { const run = this.run(id); if (run) { Object.assign(run, fields); this.save(); } }
}
