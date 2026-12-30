// The whole state is one small JSON file, replaced in one step.
import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fail } from './errors.mjs';

const EMPTY = { version: 1, series: [], episodes: [], channelID: null, job: null };
export const newID = prefix => prefix + randomUUID().replaceAll('-', '').slice(0, 12);

export function openDB(dir) {
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  const file = path.join(dir, 'state.json');
  let state = structuredClone(EMPTY), problem = null;
  if (fs.existsSync(file)) {
    try {
      state = JSON.parse(fs.readFileSync(file, 'utf8'));
      if (state.version !== 1 || !Array.isArray(state.episodes) || !Array.isArray(state.series)) throw Error('unknown format');
    } catch {
      // Keep the unreadable file and refuse writes instead of replacing it.
      state = structuredClone(EMPTY); problem = `数据文件读不出来，已停止写入：${file}`;
    }
  }
  return {
    dir,
    get state() { return state; },
    get problem() { return problem; },
    /** Applies a change and saves it. If either fails, nothing changes. */
    commit(change) {
      if (problem) fail(problem);
      const next = structuredClone(state), result = change(next), temp = `${file}.${randomUUID()}.tmp`;
      try {
        fs.writeFileSync(temp, JSON.stringify(next, null, 2), { mode: 0o600, flush: true });
        fs.renameSync(temp, file);
      } catch (e) { fs.rmSync(temp, { force: true }); throw e; }
      state = next;
      return result;
    },
  };
}
export const episodeIn = (state, id) => state.episodes.find(e => e.id === id) ?? fail('找不到这张订单');
export const videoIn = (state, id, video) => episodeIn(state, id).videos.find(v => v.id === video) ?? fail('找不到这条视频');

export function text(value, limit, name, required = false) {
  const out = typeof value === 'string' ? value.trim() : '';
  if (required && !out) fail(`${name}不能为空`);
  if ([...out].length > limit) fail(`${name}最多 ${limit} 个字`);
  return out;
}
export function day(value) {
  if (!value) return null;
  const at = /^\d{4}-\d\d-\d\d$/.test(value) ? new Date(value + 'T00:00:00Z') : null;
  if (!at || Number.isNaN(+at) || at.toISOString().slice(0, 10) !== value) fail('日期要写成 2027-01-06');
  return value;
}
