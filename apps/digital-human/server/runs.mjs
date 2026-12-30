// Starting, watching, stopping and recovering runs. A paid run needs the
// owner's confirmed budget, and nothing is ever submitted twice by itself.
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import { fail } from '#service';
import { newID, now, RUN_ID } from './lab.mjs';
import { checkedMedia, inspect, isPicture, PATH } from './media.mjs';
import { estimate, onNode, ownerEngine, runnable } from './methods.mjs';
import { NodeFailure, resumeOnNode, runOnNode } from './node.mjs';
import { attempt, nodeReceipt, openTask, retalkState } from './receipts.mjs';

const RUNNERS = new URL('./runners', import.meta.url).pathname;
const ENDED = ['failed', 'interrupted', 'cancelled'], ACTIVE = ['running', 'stopping'];
const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
const sleep = ms => new Promise(done => setTimeout(done, ms));
const age = date => (Date.now() - Date.parse(date)) / 1000;
export const active = run => ACTIVE.includes(run.status);

export function tail(file, bytes = 16_384) {
  try {
    const fd = fs.openSync(file, 'r');
    try { const size = fs.fstatSync(fd).size, data = Buffer.alloc(Math.min(size, bytes)); fs.readSync(fd, data, 0, data.length, size - data.length); return data.toString('utf8'); } finally { fs.closeSync(fd); }
  } catch { return null; }
}
const lastLines = file => (tail(file) ?? '运行失败').split(/\r?\n/).filter(Boolean).slice(-6).join('\n').slice(-800);

export class Runs {
  constructor(lab, methods) { this.lab = lab; this.methods = methods; this.watching = new Set(); this.remote = new Map(); }
  method(id) { return this.methods.find(m => m.id === id); }
  busy(run) { return active(run) || this.watching.has(run.id) || this.remote.has(run.id); }
  onNodeWithReceipt(run) { return onNode(this.method(run.method)) && nodeReceipt(this.lab.runFolder(run.id), run.id); }

  /** After a restart: watch known jobs again. What cannot be known is said so. */
  recover() {
    for (const run of this.lab.runs.filter(active)) {
      if (run.local_attempt) this.watch(run.id);
      else if (this.onNodeWithReceipt(run) && run.status === 'running') this.reattach(run.id);
      else this.lab.update(run.id, { status: 'interrupted', error: '服务重启，旧任务未确认结束；不要重复付费提交。若已保存任务回执，可恢复取回。' });
    }
  }

  // MARK: start

  replay({ request, method, video, voice, text }) {
    if (!request) return null;
    if (this.lab.record.deleted_request_ids?.includes(request)) fail('该提交已删除，不会重新生成');
    const prior = this.lab.runs.find(r => r.request_id === request);
    if (prior && (prior.method !== method || prior.video !== video || prior.voice !== voice || (prior.prompt ?? '') !== text)) fail('提交 ID 已绑定不同的运行');
    return prior ?? null;
  }
  /** An earlier run of the same thing whose end or cost is not known. */
  unsettled(prior, m) {
    if (prior.method === 'videoretalk-bailian' && ['interrupted', 'cancelled'].includes(prior.status)) return !this.retalkMayRepeat(prior, true);
    return prior.status === 'interrupted' && (!m.free || this.onNodeWithReceipt(prior));
  }
  retalkMayRepeat(run, needsLocalEnd) {
    const folder = this.lab.runFolder(run.id), state = retalkState(folder, run.id);
    if (state !== 'absent') return state === 'terminal';
    return !needsLocalEnd || (!this.busy(run) && ['done', 'failed', 'stopped', 'timeout'].includes(attempt(folder, run.local_attempt)?.state));
  }
  budget(m, quote, confirmed) {
    if (m.free) return 0;
    if (!(quote > 0) || !Number.isFinite(quote) || !(confirmed > 0) || !Number.isFinite(confirmed)) fail('没有有效费用估算及明确的预算确认');
    const least = m.provider === 'hf' ? Math.max(0.30, quote) : quote, slack = 1e-7;
    if (confirmed + slack < least) fail(`预算不足；这次至少需要确认 $${least.toFixed(3)}`);
    // The HF command takes whole cents; never round up what the owner allowed.
    const budget = m.provider === 'hf' ? Math.floor(confirmed * 100 + slack) / 100 : confirmed;
    return budget + slack >= least ? budget : fail('请以整美分确认足够的预算');
  }
  async start({ method, video, voice, prompt = '', confirmed, request }) {
    const { lab } = this, text = prompt.trim(), wanted = { request, method, video, voice, text };
    lab.requireWritable();
    if (request && !UUID.test(request)) fail('无效的提交 ID');
    const repeated = this.replay(wanted); if (repeated) return repeated;
    const m = this.method(method) ?? fail('没有这个方案');
    if (!runnable(m)) fail(`${m.name} 是外部服务：在那边做好后用「导入结果」放进来`);
    const v = lab.source(video), a = lab.source(voice);
    if (m.needs.includes('video') && !['video', 'image'].includes(v?.kind)) fail('先选一段视频素材');
    if (m.needs.includes('voice') && a?.kind !== 'voice') fail('先选一段声音素材');
    if (m.needs.includes('prompt') && !text) fail('这个方案要一句画面描述');
    if (Buffer.byteLength(text) > 8000) fail('画面描述过长');
    if (!v || !a) fail('请选择有效的视频和声音');
    const picture = checkedMedia(v.path, v.kind).file, sound = checkedMedia(a.path, 'voice').file;
    if (v.kind === 'image' && (onNode(m) || !await isPicture(picture))) fail('此方案需要有效视频或图片');
    const videoS = v.kind === 'image' ? 5 : await inspect(picture, { video: true }), voiceS = await inspect(sound, { audio: true });
    if (videoS < 0.1 || voiceS < 0.1 || voiceS > 120) fail('参考视频需有效；声音需为 0.1–120 秒');
    if (m.max_voice_s && voiceS > m.max_voice_s) fail(`${m.name} 一次最多 ${Math.trunc(m.max_voice_s)} 秒声音`);
    // Another page or agent may have acted while the files were read.
    lab.requireWritable();
    const meanwhile = this.replay(wanted); if (meanwhile) return meanwhile;
    if (lab.source(video)?.path !== v.path || lab.source(voice)?.path !== a.path) fail('素材已经改变，请重新选择');
    const same = lab.runs.filter(r => r.method === method && r.video === video && r.voice === voice), current = same.find(r => this.busy(r));
    if (current) fail(`相同素材已有运行 ${current.id}，请查看结果，勿重复提交。`);
    if (m.provider === 'kaggle' && lab.runs.some(r => r.method === method && (this.busy(r) || this.taskOf(r)))) fail('Kaggle 有运行尚未确认结束，可恢复原任务；不要重传素材。');
    if (same.some(r => this.unsettled(r, m))) fail('先核对中断的旧任务；不能确认费用和状态时勿重复生成。');
    const quote = estimate(m, voiceS, videoS), budget = this.budget(m, quote, confirmed), node = onNode(m);
    if (node && this.remote.size) fail('GNM Worknode 已有运行进行中');
    if (node && videoS > 60) fail('GNM 参考视频须不超过60秒，声音不超过120秒');

    const id = newID('r'), folder = lab.runFolder(id), output = `${folder}/result.mp4`, started = now();
    fs.mkdirSync(folder, { recursive: true, mode: 0o700 });
    const run = { id, method, method_name: m.name, video, voice, prompt: text || undefined, status: 'running', created_at: started, started_at: started, output, request_id: request, expected_voice_s: voiceS, ratings: {} };
    if (m.free) Object.assign(run, { cost_usd: 0, cost_note: node ? 'Worknode 本地计算' : '免费额度' });
    else Object.assign(run, { estimated_usd: quote, budget_usd: budget, cost_note: '实际费用待核实' });
    if (!node) run.local_attempt = randomUUID();
    // On disk before anything starts, so a crash can never hide a submission.
    try { lab.change(record => record.runs.unshift(run)); } catch { fail('未能保存运行回执，因此没有启动生成。'); }
    if (node) this.remotely(id, signal => runOnNode({ id, folder, video: picture, voice: sound, output, maya: method === 'gnm-maya-worknode', engine: ownerEngine(m), signal }));
    else {
      fs.writeFileSync(`${folder}/prompt.txt`, text, { mode: 0o600 });
      const values = { video: picture, voice: sound, out: output, run_dir: folder, prompt: text, prompt_file: `${folder}/prompt.txt`, scripts: RUNNERS, budget_usd: budget.toFixed(2) };
      this.launch(id, m.argv.map(arg => arg.replace(/\{(\w+)\}/g, (all, name) => values[name] ?? all)));
    }
    return lab.run(id);
  }

  // MARK: jobs on this Mac

  /** The supervisor keeps running when this service is updated or restarted;
   *  its receipt file is the only thing that says how the attempt ended. */
  launch(id, command) {
    const run = this.lab.run(id), folder = this.lab.runFolder(id), log = `${folder}/run.log`;
    const limit = this.method(run.method)?.provider === 'kaggle' ? '52200' : '3600';
    try {
      fs.appendFileSync(log, `${command.join(' ')}\n`, { mode: 0o600 });
      const out = fs.openSync(log, 'a');
      // The short-lived shell gives the supervisor to launchd, out of PM2's reach.
      const child = spawn('/bin/sh', ['-c', '"$@" </dev/null & exit 0', 'sh', 'python3', `${RUNNERS}/neo-dh-supervise.py`, run.local_attempt, limit, ...command],
        { cwd: folder, detached: true, stdio: ['ignore', out, out], env: { ...process.env, PATH, NEO_DH_RUN_DIR: folder, PYTHONDONTWRITEBYTECODE: '1' } });
      child.on('error', () => this.lab.update(id, { status: 'failed', error: '无法启动本机运行器；未提交。', finished_at: now() }));
      child.unref(); fs.closeSync(out);
    } catch (e) { console.error(e); this.lab.update(id, { status: 'failed', error: '无法启动本机运行器；未提交。', finished_at: now() }); return; }
    this.watch(id);
  }
  async watch(id) {
    if (this.watching.has(id)) return;
    this.watching.add(id);
    const began = Date.now();
    try {
      for (let run; (run = this.lab.run(id)) && active(run); await sleep(1000)) {
        const receipt = attempt(this.lab.runFolder(id), run.local_attempt), state = receipt?.state;
        if (['done', 'failed', 'timeout', 'stopped'].includes(state)) { await this.finish(id, state === 'done' ? 0 : 1, state === 'stopped'); break; }
        const silent = receipt?.updated && Date.now() / 1000 - receipt.updated > (state === 'verifying' ? 240 : 135);
        const longest = this.method(run.method)?.provider === 'kaggle' ? 52_500 : 3_900;
        if (silent || age(run.started_at ?? run.created_at) > longest || (!receipt && Date.now() - began > 15_000)) {
          this.lab.update(id, { status: 'interrupted', error: '没有完整的结束回执，远端任务状态未知；未重新生成。' }); break;
        }
      }
    } catch (e) { console.error(e); } finally { this.watching.delete(id); }
  }

  // MARK: jobs on the paired node

  async remotely(id, work) {
    const control = new AbortController(), log = `${this.lab.runFolder(id)}/run.log`; let code = 0, note;
    this.remote.set(id, control);
    try { note = await work(control.signal); } catch (e) { code = e instanceof NodeFailure ? 1 : 75; note = e.message; }
    try { fs.writeFileSync(log, String(note), { mode: 0o600 }); } catch {}
    this.remote.delete(id);
    await this.finish(id, code, control.signal.aborted).catch(console.error);
  }
  reattach(id) { this.remotely(id, signal => resumeOnNode(id, `${this.lab.runFolder(id)}/result.mp4`, signal)); }

  // MARK: ending

  async finish(id, code, stopped) {
    const first = this.lab.run(id); if (!first || !active(first)) return;
    const token = first.local_attempt, length = code === 0 ? await inspect(first.output, { video: true, audio: true }).catch(() => null) : null;
    const run = this.lab.run(id); if (!run || !active(run) || run.local_attempt !== token) return;
    const m = this.method(run.method), paid = m?.free === false, margin = run.method === 'happywan-r2v' ? 1.9 : 0.35;
    run.finished_at = now();
    if (run.started_at) run.wall_s = Math.round(age(run.started_at) * 10) / 10;
    if (run.status === 'stopping' || stopped) Object.assign(run, { status: 'cancelled', error: '本机等待已停止。若提供方已接收任务，仍可能执行和计费；请核对远端记录。' });
    else if (length && (run.expected_voice_s === undefined || Math.abs(length - run.expected_voice_s) <= margin)) Object.assign(run, { status: 'done', output_duration_s: length });
    else {
      // VideoRetalk writes its receipt before it creates a paid task, so no
      // receipt (or a terminal one) proves that nothing is still running.
      const settled = run.method === 'videoretalk-bailian' && token && this.retalkMayRepeat(run, false);
      const unknown = code !== 0 && ((paid && !settled) || (code === 75 && this.onNodeWithReceipt(run)));
      run.status = unknown ? 'interrupted' : 'failed';
      run.error = code === 0 ? '成品缺失、损坏或音视频时长不完整，未标记完成。' : lastLines(`${this.lab.runFolder(id)}/run.log`);
      if (unknown) run.error += '\n远端状态及实际费用未确认，不会自动重新提交。';
    }
    if (paid) { delete run.cost_usd; run.cost_note = '实际费用待核实'; }
    this.lab.save();
  }
  cancel(id) {
    const run = this.lab.run(id); if (run?.status !== 'running') fail('这次运行不在进行中');
    this.lab.requireWritable();
    // The supervisor watches this file and lets the provider clean up first.
    if (UUID.test(run.local_attempt ?? '')) fs.writeFileSync(`${this.lab.runFolder(id)}/attempt-${run.local_attempt}.stop`, '', { mode: 0o600 });
    this.lab.update(id, { status: 'stopping' });
    this.remote.get(id)?.abort();
  }

  // MARK: asking again for an accepted job

  taskOf(run) { return ENDED.includes(run.status) && !run.imported && RUN_ID.test(run.id) && !this.busy(run) ? openTask(this.lab.runFolder(run.id), run.method) : null; }
  canResume(run) { return Boolean(this.taskOf(run)) || (ENDED.includes(run.status) && !this.busy(run) && this.onNodeWithReceipt(run)); }
  resume(id) {
    const run = this.lab.run(id); if (!run || !this.canResume(run)) fail('没有可恢复的原任务；不会重新生成');
    const task = this.taskOf(run), folder = this.lab.runFolder(id), output = `${folder}/result.mp4`;
    if (!task && this.remote.size) fail('已有 Worknode 任务在查询或运行');
    this.lab.change(record => {
      const next = record.runs.find(r => r.id === id);
      delete next.error; delete next.finished_at; next.status = 'running'; next.output = output;
      if (task) Object.assign(next, { started_at: now(), local_attempt: randomUUID() });
    });
    if (!task) return this.reattach(id);
    const command = task === 'videoretalk' ? [`${RUNNERS}/neo-dh-videoretalk.py`, folder, output] : [`${RUNNERS}/neo-dh-providers.py`, task, folder, output];
    this.launch(id, ['python3', ...command, '--resume-only']);
  }
}
