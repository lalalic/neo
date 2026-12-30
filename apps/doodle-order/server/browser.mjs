// Browser jobs. WebHelm's YouTube Actions do the work in the owner's Chrome;
// this only asks, one job at a time, and records what came back.
import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { episodeIn, videoIn } from './db.mjs';
import { fail } from './errors.mjs';
import { videoPath } from './media.mjs';
import { TAKE_DOWN } from './orders.mjs';
import { mustBePublishable } from './videos.mjs';

/** Runs one YouTube Action. Returns its result, or null when nothing usable came back. */
export function webhelm(action, config, dir) {
  const file = path.join(dir, `job-${randomUUID()}.json`), home = os.homedir();
  fs.writeFileSync(file, JSON.stringify(config), { mode: 0o600 });
  const args = ['platform', 'run', 'youtube', action, '--auto-session', '--timeout-ms', action === 'publish' ? '1200000' : '180000', '--config', file];
  const env = { HOME: home, USER: os.userInfo().username, LANG: 'en_US.UTF-8', PATH: `${home}/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin` };
  return new Promise(done => execFile(`${home}/.local/bin/webhelm`, args, { env, maxBuffer: 16 * 1024 * 1024 }, (_error, stdout) => {
    fs.rmSync(file, { force: true });
    try { const out = JSON.parse(stdout); done(out.result ?? out); } catch { done(null); }
  }));
}

function begin(db, action, summary) {
  if (db.state.job?.running) fail('浏览器正在做上一件事，等它完成');
  db.commit(s => { s.job = { action, running: true, at: new Date().toISOString(), ok: null, summary, result: null }; });
}
function finish(db, ok, summary, result) {
  db.commit(s => { Object.assign(s.job, { running: false, ok, summary, result: result ? JSON.stringify(result, null, 2).slice(0, 20_000) : null }); });
}
/** After a restart, what a job did is unknown: never assume, never repeat. */
export function recover(db) {
  if (db.problem || (!db.state.job?.running && !db.state.episodes.some(e => e.videos.some(v => v.status === 'uploading')))) return;
  db.commit(s => {
    if (s.job?.running) Object.assign(s.job, { running: false, ok: false, summary: '中途退出，结果未知' });
    for (const v of s.episodes.flatMap(e => e.videos)) if (v.status === 'uploading') Object.assign(v, { status: 'unverified', note: '上传时中断，请先到 YouTube Studio 核实' });
  });
}
export function setChannel(db, id) {
  const channelID = String(id ?? '').trim();
  if (!/^UC[\w-]{22}$/.test(channelID)) fail('频道 ID 以 UC 开头，共 24 位');
  db.commit(s => { s.channelID = channelID; });
}

// Each job starts at once and returns a promise for its end.
export function checkBrowser(db, run = webhelm) {
  begin(db, 'inspect', '正在检查 YouTube 登录…');
  const channel = db.state.channelID;
  return run('inspect', channel ? { expected_channel_id: channel } : {}, db.dir).then(r => finish(db, r?.status === 'ready', r?.status === 'ready' ? `已登录，可以上传。频道 ${r.channel_id}` : `不能用：${r?.reason ?? r?.status ?? '没有返回结果'}`, r));
}
export function readChannel(db, mode, run = webhelm) {
  if (!['posts', 'comments'].includes(mode)) fail('只能读 posts 或 comments');
  const channel = db.state.channelID ?? fail('先填频道 ID');
  begin(db, 'monitor', mode === 'posts' ? '正在读取视频数据…' : '正在读取评论…');
  return run('monitor', { mode, content_type: 'shorts', expected_channel_id: channel }, db.dir).then(r => finish(db, r?.status === 'ok', r?.status === 'ok' ? `读到 ${r[mode]?.length ?? 0} 条（最多显示 30 条）` : `没有读到：${r?.reason ?? '没有返回结果'}`, r));
}
/** Uploads as PRIVATE. The owner sets the time and the AI label in Studio. */
export function uploadPrivate(db, id, video, confirm, run = webhelm) {
  const e = episodeIn(db.state, id), v = videoIn(db.state, id, video);
  if (confirm !== true) fail('需要确认上传');
  mustBePublishable(e);
  if (v.status !== 'approved' || !v.file) fail('先审核通过这条视频');
  const channel = db.state.channelID ?? fail('先填频道 ID');
  const attempt = `doodle-${randomUUID()}`, label = `Original art drawn by hand on iPad.${v.usesAI ? ' Animation made with AI.' : ''}`;
  begin(db, 'publish', '正在以不公开方式上传…');
  db.commit(s => { Object.assign(videoIn(s, id, video), { status: 'uploading', attempt }); });
  return run('publish', {
    title: v.title, desc: v.desc ? `${v.desc}\n\n${label}` : label, visibility: 'PRIVATE', made_for_kids: false, content_type: 'shorts',
    video: videoPath(db, id, v.file), confirm_publish: true, publication_attempt_id: attempt, expected_account: channel,
  }, db.dir).then(r => {
    const sure = Boolean(r?.post_id) && r.requires_manual_reconciliation !== true;
    db.commit(s => {
      const refused = episodeIn(s, id).mayPublish !== true;
      Object.assign(videoIn(s, id, video), { status: sure ? 'uploaded' : 'unverified', postURL: r?.post_url ?? null, note: refused ? TAKE_DOWN : sure ? `已不公开上传。到 Studio 设时间${v.usesAI ? '和 AI 标注' : ''}再公开` : '结果不确定。先到 YouTube Studio 核实，不会自动重传' });
    });
    finish(db, sure, sure ? '已不公开上传' : '上传结果需要你核实', r);
  });
}
